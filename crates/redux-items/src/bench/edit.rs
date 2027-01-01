use serde_json::{json, Value};

use super::affixes::{choose_roll, kind_of, roll_tiers, series_named, slot_options, target, tier_rows};
use super::{as_number, as_text, bases, lists, modifiers, runes, show, special, variants, Bench};
use crate::data::ItemData;
use crate::item::{AffixSlot, Item};
use crate::range::Range;

/// What a command asks the build session to store.
#[derive(Clone, Debug, Default)]
pub enum Change {
    #[default]
    None,
    Item(Box<Item>),
    Equip {
        item: Box<Item>,
        slot: String,
    },
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub value: Value,
    pub change: Change,
}

impl From<Value> for Answer {
    fn from(value: Value) -> Self {
        Answer { value, change: Change::None }
    }
}

const EDITS: [&str; 11] = [
    "item_customize",
    "set_item_rune",
    "set_item_props",
    "set_item_base_choice",
    "sanctify_item",
    "set_item_variant",
    "set_item_shape",
    "set_item_enchant",
    "set_item_crucible",
    "set_item_anoint",
    "corrupt_item",
];

/// Answers an item command from the item data and the build's own items, or None for a command of another area.
pub fn answer(data: &ItemData, bench: &Bench, method: &str, params: &Value) -> Option<Result<Answer, String>> {
    if EDITS.contains(&method) {
        return Some(edit(data, bench, method, params));
    }
    let item = || bench.required(data, params);
    let poe2 = data.is_poe2();
    let value = match method {
        "list_slots" => Ok(bench.slot_rows()),
        "get_items" => Ok(bench.item_rows(data)),
        "item_detail" => bench.detail(data, params),
        "parse_item" => params["text"].as_str().map(|t| show::parsed(poe2, &Item::from_raw(data, t))).ok_or_else(|| "params.text is required".into()),
        "item_db_list" => bench.database_rows(data, params),
        "item_db_raw" => lists::named(data, params).map(|i| json!({ "raw": i.raw })),
        "item_raw" => bench.held(params).map(|i| json!({ "raw": i.text(data) })),
        "item_prepare_preview" => bench.prepare(data, params),
        "body_runes" => Ok(runes::body_runes(data, bench)),
        "item_tooltip" => bench.tooltip_row(data, params, None),
        "craft_bases" => bench.craft_bases(data, params),
        "list_bases" => bench.list_bases(data, params),
        "list_affixes" => bench.list_affixes(data, params),
        "item_regex_pool" => bench.regex_pool(data, params),
        "item_affixes" => item().map(|i| bench.affix_rows(data, &i)),
        "item_affix_rolls" => item().and_then(|i| {
            let (suffix, index) = target(&i, params)?;
            Ok(json!({ "tiers": tier_rows(&roll_tiers(data, &i, &series_named(data, &i, suffix, index, &params["seriesId"])?)) }))
        }),
        "item_runes" => item().map(|i| runes::show(data, &i)),
        "item_variants" => item().map(|i| variants::show(data, &i)),
        "item_shape" => item().map(|i| special::shape(data, &i)),
        "item_enchants" => item().map(|i| special::enchants(data, &i, params)),
        "item_crucible" => item().map(|i| bench.crucible(data, &i)),
        "catalyst_info" => item().map(|i| special::catalyst(poe2, &i)),
        "item_customization" => item().map(|i| bench.customization(data, &i, params)),
        "item_modifier_options" => item().and_then(|i| modifiers::options(data, &i, params)),
        "item_anoints" => item().map(|i| bench.anoints(&i, poe2, params["withNodes"] == true)),
        "item_corruptions" => item().map(|i| special::corruptions(data, &i)),
        "item_edit" => return Some(bench.replace(data, params)),
        "equip_item_raw" => return Some(bench.equip_text(data, params)),
        "item_db_equip" => return Some(bench.equip_database(data, params)),
        "craft_item" => return Some(bench.craft_new(data, params)),
        "craft_rare" => return Some(bench.craft_rare_new(data, params)),
        _ => return None,
    };
    Some(value.map(Answer::from))
}

fn edit(data: &ItemData, bench: &Bench, method: &str, params: &Value) -> Result<Answer, String> {
    let mut item = bench.required(data, params)?;
    let poe2 = data.is_poe2();
    let operation = match method {
        "item_customize" => as_text(&params["operation"]).unwrap_or_default(),
        "set_item_rune" => "rune".into(),
        "set_item_props" => "props".into(),
        "set_item_base_choice" => "base".into(),
        "sanctify_item" => "sanctify".into(),
        "set_item_variant" => "variant".into(),
        "set_item_shape" => "shape".into(),
        "set_item_enchant" => "enchant".into(),
        "set_item_crucible" => "crucible".into(),
        "set_item_anoint" => "anoint".into(),
        _ => "corruption".to_string(),
    };
    bench.apply(data, &mut item, &operation, params)?;
    item.reread(data);
    let value = match method {
        "item_customize" => bench.customization(data, &item, params),
        "set_item_rune" => runes::show(data, &item),
        "set_item_base_choice" | "set_item_variant" => variants::show(data, &item),
        "set_item_shape" => special::shape(data, &item),
        "set_item_enchant" => special::enchants(data, &item, params),
        "set_item_crucible" => bench.crucible(data, &item),
        "set_item_anoint" => bench.anoints(&item, poe2, params["withNodes"] == true),
        _ => json!({ "ok": true }),
    };
    let change = if params["raw"].is_null() { Change::Item(Box::new(item)) } else { Change::None };
    Ok(Answer { value, change })
}

impl Bench {
    fn held(&self, params: &Value) -> Result<&Item, String> {
        as_number(&params["itemId"]).and_then(|id| self.items.get(&(id as i64))).ok_or_else(|| "unknown item id".into())
    }

    fn required(&self, data: &ItemData, params: &Value) -> Result<Item, String> {
        if params["raw"].is_null() {
            let shown = || format!("unknown item id {}", as_text(&params["itemId"]).unwrap_or_else(|| "nil".into()));
            return self.held(params).cloned().map_err(|_| shown());
        }
        if !params["itemId"].is_null() {
            return Err("provide raw or itemId, not both".into());
        }
        let raw = params["raw"].as_str().ok_or("raw item text is required")?;
        let item = Item::from_raw(data, raw);
        if item.base.is_none() {
            return Err("unrecognised item text".into());
        }
        Ok(item)
    }

    fn apply(&self, data: &ItemData, item: &mut Item, operation: &str, params: &Value) -> Result<(), String> {
        match operation {
            "affix" => self.set_affix(data, item, params),
            "props" => {
                special::set_props(data.is_poe2(), item, params);
                Ok(())
            }
            "rune" => runes::set(data, item, params),
            "variant" => item.set_variant(data, params),
            "base" => item.set_base_choice(data, &params["value"]),
            "shape" => {
                special::set_shape(data, item, params);
                Ok(())
            }
            "crucible" => self.set_crucible(data, item, params),
            "enchant" => special::set_enchant(data, item, params),
            "anoint" => self.set_anoint(item, params),
            "corruption" => special::corrupt(data, item, params),
            "sanctify" => special::set_sanctified(data, item, params),
            "normalize" => {
                item.normalise_quality(data);
                Ok(())
            }
            "copy_anoints" | "copy_augments" => self.copy(data, item, operation == "copy_augments", params),
            "rune_sockets" => modifiers::set_sockets(data, item, params),
            "vaal_modifier" => modifiers::add_vaal(data, item, params),
            "add_modifier" if params["implicit"] == true => modifiers::add_implicit(data, item, params),
            "add_modifier" => modifiers::add_modifier(data, item, params),
            "modifier" => modifiers::edit_line(data, item, params),
            _ => Err("unknown customization operation".into()),
        }
    }

    fn set_affix(&self, data: &ItemData, item: &mut Item, params: &Value) -> Result<(), String> {
        let (suffix, index) = target(item, params)?;
        let (mod_id, range) = if params["seriesId"].is_null() {
            let mod_id = as_text(&params["modId"]).unwrap_or_else(|| "None".into());
            if mod_id != "None" && !slot_options(data, item, Some(kind_of(suffix)), suffix, index).iter().any(|s| s.ids.contains(&mod_id)) {
                return Err("affix is not compatible with this item".into());
            }
            let range = params["range"].as_f64();
            if !params["range"].is_null() && !range.is_some_and(|r| (0.0..=1.0).contains(&r)) {
                return Err("invalid affix roll".into());
            }
            (mod_id, range.unwrap_or(data.default_range))
        } else {
            let series = series_named(data, item, suffix, index, &params["seriesId"])?;
            choose_roll(&roll_tiers(data, item, &series), params["relativePosition"].as_f64())?
        };
        let slots = &mut item.affix_list_mut(suffix).slots;
        if slots.len() <= index {
            slots.resize(index + 1, AffixSlot::none());
        }
        slots[index] = AffixSlot { mod_id, range: Some(Range::One(range)), flags: slots[index].flags };
        special::recraft(data, item);
        Ok(())
    }

    fn copy(&self, data: &ItemData, item: &mut Item, augments: bool, params: &Value) -> Result<(), String> {
        if augments && !data.is_poe2() {
            return Err("copy is not available for this game".into());
        }
        let slot = as_text(&params["sourceSlot"]).unwrap_or_else(|| item.primary_slot(data.is_poe2()));
        if self.item_in(&slot).is_none() {
            return Err("no equipped item in the source slot".into());
        }
        if !self.item_fits(data, item, &slot) {
            return Err("source slot is not compatible with this item".into());
        }
        let enchants = item.enchant_lines.clone();
        self.copy_worn(data, item, augments, true, &slot);
        if augments {
            item.enchant_lines = enchants;
        }
        Ok(())
    }

    /// PoB's copy of the worn item's anoint, augments and Eldritch implicits onto a new item.
    pub fn copy_worn(&self, data: &ItemData, item: &mut Item, extras: bool, overwrite: bool, slot: &str) {
        let Some(worn) = self.item_in(slot) else {
            return;
        };
        let Some(base) = item.base.clone() else {
            return;
        };
        let free = item.enchant_lines.is_empty() || overwrite;
        if data.is_poe2() {
            if item.name == "Tabula Rasa, Garment" {
                return;
            }
            if special::can_anoint(item) && free && !(item.corrupted || item.mirrored || item.sanctified) {
                item.enchant_lines = worn.enchant_lines.clone();
            }
            if extras {
                self.copy_augments(data, item, slot, overwrite);
            }
            item.reread(data);
            return;
        }
        let anointable = special::can_anoint(item) && !base.has("cannotBeAnointed") && base.sub_type.as_deref() != Some("Talisman");
        if anointable && free && worn.enchant_lines.len() == 1 {
            item.enchant_lines = worn.enchant_lines.clone();
        }
        if item.influences[..6].iter().any(|on| *on) {
            return;
        }
        let modifiable = !(item.corrupted || item.mirrored);
        let eldritch = matches!(base.kind.as_str(), "Helmet" | "Body Armour" | "Gloves" | "Boots") && matches!(item.rarity.as_str(), "NORMAL" | "MAGIC" | "RARE");
        if extras && eldritch && modifiable && (item.implicit_lines.is_empty() || overwrite) && (worn.influences[6] || worn.influences[7]) {
            item.implicit_lines = worn.implicit_lines.clone();
            item.influences[6..].copy_from_slice(&worn.influences[6..]);
        }
        let free = item.enchant_lines.is_empty() || overwrite;
        if (base.has("weapon") || base.kind == "Body Armour") && free && modifiable {
            item.enchant_lines = worn.enchant_lines.clone();
        }
        item.reread(data);
    }

    fn prepare(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let raw = params["raw"].as_str().ok_or("item text is required")?;
        let normalise = params["normalise"] != false;
        let mut item = Item::from_raw(data, raw);
        let Some(base) = item.base.clone() else {
            return Ok(json!({}));
        };
        let slot = if data.is_poe2() {
            match () {
                () if base.tag("onehand") || base.tag("twohand") => "Weapon 1",
                () if base.tag("shield") || base.tag("focus") => "Weapon 2",
                () => &base.kind,
            }
        } else if base.has("weapon") {
            "Weapon 1"
        } else {
            &base.kind
        };
        if data.is_poe2() || normalise {
            self.copy_worn(data, &mut item, true, false, slot);
        }
        if normalise {
            item.normalise_quality(data);
            item.build(data);
        }
        Ok(json!({ "raw": item.text(data) }))
    }

    pub(super) fn next_id(&self) -> i64 {
        (1..).find(|id| !self.items.contains_key(id)).unwrap_or(1)
    }

    fn replace(&self, data: &ItemData, params: &Value) -> Result<Answer, String> {
        let text = params["text"].as_str().filter(|t| !t.is_empty()).ok_or("params.text is required")?;
        let mut item = Item::from_raw(data, text);
        if item.base.is_none() {
            return Err("unrecognised item text (check the base type line)".into());
        }
        let id = if params["itemId"].is_null() { self.next_id() } else { self.held(params).map(|_| as_number(&params["itemId"]).unwrap_or(0.0) as i64)? };
        item.id = Some(id);
        Ok(Answer { value: json!({ "ok": true, "itemId": id, "name": item.name }), change: Change::Item(Box::new(item)) })
    }

    fn open(&self, slot: &super::Slot) -> bool {
        slot.node_id.is_none_or(|n| self.allocated.contains(&n))
    }

    fn strict_slot(&self, data: &ItemData, item: &Item, wanted: Option<&str>) -> Result<Option<String>, String> {
        let family = wanted.map(|w| w.to_ascii_lowercase().replace([' ', '_', '-'], ""));
        if let (Some(wanted), Some(family)) = (wanted, &family) {
            if !matches!(family.as_str(), "ring" | "flask" | "charm" | "jewel") {
                let name = self.resolve_slot(wanted)?;
                if let Some((slot, node)) = self.slot(&name).and_then(|s| Some((s, s.node_id?))).filter(|(s, _)| !self.open(s)) {
                    return Err(format!("{} is not allocated, so a jewel there would do nothing. Allocate node {node} first.", slot.name));
                }
                return Ok(Some(name));
            }
        }
        let (mut fits, mut taken) = (Vec::new(), Vec::new());
        for slot in &self.slots {
            let named = family.as_ref().is_none_or(|f| slot.name.to_ascii_lowercase().starts_with(f.as_str()));
            if !named || slot.inactive || !slot.shown || !self.open(slot) || !self.item_fits(data, item, &slot.name) {
                continue;
            }
            if slot.item == 0 {
                return Ok(Some(slot.name.clone()));
            }
            fits.push(slot.name.clone());
            taken.push(format!("{} holds {}", slot.name, self.items.get(&slot.item).map_or("an item", |i| &i.name)));
        }
        if fits.len() > 1 {
            return Err(format!("Every slot this item fits is taken ({}). Pass the slot to replace.", taken.join("; ")));
        }
        Ok(fits.pop())
    }

    fn choose_slot(&self, data: &ItemData, item: &Item, wanted: &Value, strict: bool, shown: &str) -> Result<Option<String>, String> {
        let wanted = as_text(wanted);
        let slot = if strict {
            let found = self.strict_slot(data, item, wanted.as_deref())?;
            let hint = if item.kind() == "Jewel" { "; allocate a jewel socket first" } else { "" };
            Some(found.ok_or_else(|| format!("No open slot fits {}{hint}.", item.name))?)
        } else {
            wanted.map(|w| self.resolve_slot(&w)).transpose()?
        };
        match slot {
            Some(slot) if !self.item_fits(data, item, &slot) => Err(format!("{shown}{slot}")),
            Some(slot) => Ok(Some(slot)),
            None => Ok(self.slots.iter().find(|s| !s.inactive && self.item_fits(data, item, &s.name)).map(|s| s.name.clone())),
        }
    }

    fn equip_text(&self, data: &ItemData, params: &Value) -> Result<Answer, String> {
        let text = params["text"].as_str().ok_or("params.text (raw item text) is required")?;
        let item = Item::from_raw(data, text);
        if item.base.is_none() {
            return Err("could not parse item text (unrecognised base type or format)".into());
        }
        self.equip(data, item, &params["slot"], params["strict"] == true)
    }

    fn equip(&self, data: &ItemData, mut item: Item, slot: &Value, strict: bool) -> Result<Answer, String> {
        if item.base_name.as_deref() == Some("Timeless Jewel") && !item.jewel.contains_key("conqueredBy") {
            let hint = if data.is_poe2() { "" } else { "; use itemText from search_timeless_seeds" };
            return Err(format!("this Timeless Jewel has no seed line, so it would change no passive{hint}"));
        }
        let slot = self.choose_slot(data, &item, slot, strict, &format!("{} does not fit ", item.name))?;
        let slot = slot.ok_or("no compatible slot found for this item; pass params.slot")?;
        let id = self.next_id();
        item.id = Some(id);
        let value = json!({
            "ok": true,
            "itemId": id,
            "slot": slot,
            "itemName": item.name,
            "replaced": self.item_in(&slot).map(|i| &i.name),
            "notCounted": item.lines_not_counted(data.is_poe2()),
        });
        Ok(Answer { value, change: Change::Equip { item: Box::new(item), slot } })
    }

    /// The item that a preview is about: a text, or a listed item with its choices made.
    pub fn previewed(&self, data: &ItemData, params: &Value) -> Result<Item, String> {
        let item = if let Some(text) = params["text"].as_str().filter(|text| !text.is_empty()) {
            Item::from_raw(data, text)
        } else if let Some(name) = as_text(&params["name"]) {
            let found = lists::named(data, params).map_err(|_| format!("unknown database item {name}; search_item_db gives the names"))?;
            let mut item = Item::from_raw(data, &found.text(data));
            if let Some(choices) = params["variants"].as_array().filter(|list| !list.is_empty()) {
                item.apply_choices(data.is_poe2(), choices, false)?;
                item.reread(data);
            }
            item
        } else {
            return Err("item_text or name is required".into());
        };
        item.base.as_ref().ok_or("could not parse the item (unrecognised base type or format)")?;
        Ok(item)
    }

    /// The slot that a request means for an item, or the only one it can go in.
    pub fn slot_for(&self, data: &ItemData, item: &Item, wanted: Option<&str>) -> Result<String, String> {
        let slot = self.strict_slot(data, item, wanted)?.ok_or_else(|| format!("No open slot fits {}.", item.name))?;
        if !self.item_fits(data, item, &slot) {
            return Err(format!("{} does not fit {slot}", item.name));
        }
        Ok(slot)
    }

    fn equip_database(&self, data: &ItemData, params: &Value) -> Result<Answer, String> {
        let poe2 = data.is_poe2();
        let mut item = Item::from_raw(data, &lists::named(data, params)?.text(data));
        let one = [params["variant"].clone()];
        let choices = match params["variants"].as_array() {
            Some(list) if !list.is_empty() => list.as_slice(),
            _ if one[0].is_null() => &[],
            _ => &one,
        };
        if !choices.is_empty() {
            item.apply_choices(poe2, choices, false)?;
            item.reread(data);
        }
        let strict = params["strict"] == true;
        let level = item.requirements.level.unwrap_or(0.0);
        if strict && level > self.level {
            let (level, own) = (level.trunc(), self.level.trunc());
            return Err(format!("{} requires character level {level}, but the build is level {own}. Pick an item at or below level {own}, or call set_level first.", item.name));
        }
        let mut out = self.equip(data, Item::from_raw(data, &item.raw), &params["slotName"], strict)?;
        if let Change::Equip { item, .. } = &out.change {
            out.value["variants"] = item.picked_names().into();
            out.value["mods"] = item.active_lines(poe2, &item.explicit_lines).into();
        }
        Ok(out)
    }

    fn placed(&self, data: &ItemData, item: Item, equip: bool, slot: &Value, strict: bool) -> Result<Change, String> {
        let shown = format!("{} does not fit slot ", item.base_name.as_deref().unwrap_or(""));
        let slot = if equip { self.choose_slot(data, &item, slot, strict, &shown)? } else { None };
        let item = Box::new(item);
        Ok(match slot {
            Some(slot) => Change::Equip { item, slot },
            None => Change::Item(item),
        })
    }

    fn craft_new(&self, data: &ItemData, params: &Value) -> Result<Answer, String> {
        let mut item = bases::requested(data, params)?;
        let id = self.next_id();
        item.id = Some(id);
        let value = json!({ "ok": true, "itemId": id, "name": item.name, "crafted": item.crafted });
        let equip = params["equip"] == true || !params["slotName"].is_null();
        Ok(Answer { value, change: self.placed(data, item, equip, &params["slotName"], params["strict"] == true)? })
    }

    fn craft_rare_new(&self, data: &ItemData, params: &Value) -> Result<Answer, String> {
        let (mut item, mut value) = self.craft_rare(data, params)?;
        let (equip, strict) = (params["equip"] != false, params["strict"] == true);
        let level = item.requirements.level.unwrap_or(0.0);
        if strict && equip && level > self.level {
            return Err(format!(
                "{} requires character level {} (base {}, ilvl {}), but the build is level {}. Pick a lower-level base from list_bases or a lower item_level.",
                item.name,
                level.trunc(),
                item.base_name.as_deref().unwrap_or(""),
                item.item_level.unwrap_or(0.0).trunc(),
                self.level.trunc()
            ));
        }
        let id = self.next_id();
        item.id = Some(id);
        let change = self.placed(data, item, equip, &params["slot"], strict)?;
        value["itemId"] = id.into();
        value["slot"] = if let Change::Equip { slot, .. } = &change { slot.as_str().into() } else { Value::Null };
        Ok(Answer { value, change })
    }
}
