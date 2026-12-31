use redux_calc::Refit;
use redux_core::{ConfigValue, Game, Gem, ItemSet, Result, SocketGroup};
use redux_data::words::MercenaryKind;
use redux_data::GemInfo;
use serde_json::{json, Value};

use super::{failed, number, place, whole, Method, Session};
use crate::reads::CALL_MERCENARY;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("add_mercenary", add_mercenary),
    ("set_mercenary", set_mercenary),
    ("set_mercenary_item", set_mercenary_item),
    ("set_mercenary_group", set_mercenary_group),
    ("add_mercenary_skill", add_skill),
    ("add_mercenary_support", add_support),
    ("remove_mercenary_skill", remove_skill),
    ("remove_mercenary_support", remove_support),
];

const NO_CALL: &str = "this build has no Order: To me! skill to summon a Mercenary; set_mercenary with hire adds it";

fn plain_gem(info: &GemInfo) -> Gem {
    let id = if info.game_id.is_empty() { &info.id } else { &info.game_id };
    Gem {
        gem_id: id.clone(),
        variant_id: info.variant_id.clone(),
        skill_id: info.granted_effect_id.clone(),
        name_spec: info.name.clone(),
        level: 1,
        count: 1,
        enabled: true,
        enable_global: [true; 2],
        ..Gem::default()
    }
}

/// Lesser, plain and Greater tiers of one support share this part of the id.
fn stem(id: &str) -> &str {
    ["Low", "Mid", "High"].iter().fold(id, |id, tier| id.strip_suffix(tier).unwrap_or(id))
}

fn text_of(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

impl Session {
    fn check_mercenary_game(&self) -> Result<()> {
        if self.game() == Game::Poe2 { Err(failed("Mercenaries are a PoE1 mechanic")) } else { Ok(()) }
    }

    fn calls_mercenary(&self) -> Result<bool> {
        Ok(self.skill_set()?.groups.iter().flat_map(|group| &group.gems).any(|gem| gem.skill_id == CALL_MERCENARY))
    }

    fn mercenary_kind(&self) -> Result<Option<&MercenaryKind>> {
        let Some(ConfigValue::String(id)) = self.config_set()?.inputs.get("mercenaryBuild") else { return Ok(None) };
        Ok(self.engine.words().mercenaries()?.iter().find(|kind| kind.id == *id))
    }

    fn mercenary_gem(&self, key: &str, within: &[String]) -> Option<&GemInfo> {
        let gems = &self.engine.skills().gems_by_id;
        let own = |id: &str| gems.get(&format!("Mercenary/{id}"));
        gems.get(key).filter(|gem| gem.id.starts_with("Mercenary/")).or_else(|| own(key)).or_else(|| within.iter().filter_map(|id| own(id)).find(|gem| gem.name.eq_ignore_ascii_case(key)))
    }

    fn is_support(&self, gem: &GemInfo) -> bool {
        self.engine.skills().effects.get(&gem.granted_effect_id).is_some_and(|own| own.support)
    }

    fn mercenary_group(&self, index: &Value) -> Result<usize> {
        let place = self.group_place(index, &Value::Null)?;
        let own = self.skill_set()?.groups[place].mercenary;
        own.then_some(place).ok_or_else(|| failed(format!("socket group {} is not a Mercenary skill", text_of(index))))
    }

    fn mercenary_edit(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Value> {
        self.edit(change)?;
        self.answer("get_mercenary")
    }

    fn push_group(&mut self, mercenary: bool, gem: Gem) -> Result<Value> {
        self.mercenary_edit(|own| {
            let ids = own.build.skill_sets.iter().flat_map(|set| set.groups.iter().chain(&set.removed_groups)).map(|group| group.id);
            let id = ids.max().map_or(1, |last| last + 1);
            own.groups_mut()?.push(SocketGroup { id, enabled: true, mercenary, main_active_skill: 1, gems: vec![gem], ..Default::default() });
            if own.build.main_socket_group == 0 {
                own.build.main_socket_group = 1;
            }
            own.refit = Refit::Group(id);
            Ok(())
        })
    }
}

fn add_mercenary(session: &mut Session, _: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    if session.calls_mercenary()? {
        return Err(failed("this build already has Order: To me!"));
    }
    let gem = session.engine.skills().gem_for_effect("", CALL_MERCENARY).ok_or_else(|| failed("the game data has no Order: To me!"))?;
    session.push_group(false, plain_gem(gem))
}

fn set_mercenary(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    if !session.calls_mercenary()? {
        return Err(failed(NO_CALL));
    }
    let kind = match params.get("type") {
        None => None,
        Some(own) if own.is_null() || own == "" || own == "NONE" => Some(None),
        Some(own) => {
            let key = text_of(own);
            let kinds = session.engine.words().mercenaries()?;
            let found = kinds.iter().find(|kind| kind.id == key).or_else(|| kinds.iter().find(|kind| kind.name.eq_ignore_ascii_case(&key)));
            Some(Some(found.ok_or_else(|| failed(format!("unknown Mercenary type {key}; get_mercenary lists the types")))?.id.clone()))
        }
    };
    let level = match params.get("level") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(own) => Some(Some(number(own).filter(|own| (1.0..=100.0).contains(own)).ok_or_else(|| failed("level takes a number from 1 to 100"))?.floor())),
    };
    let title = params.get("newItemSet").filter(|own| !own.is_null()).map(text_of);
    let chosen = match params.get("itemSetId").filter(|_| title.is_none()) {
        None => None,
        Some(own) => {
            let id = whole(own).filter(|id| session.build.item_sets.iter().any(|set| set.id == *id)).ok_or_else(|| failed("unknown item set id"))?;
            if session.character_sets().contains(&id) {
                return Err(failed("a character wears that item set; a Mercenary needs a set of its own"));
            }
            Some(id)
        }
    };
    session.mercenary_edit(|own| {
        let inputs = &mut own.config_set_mut()?.inputs;
        for (name, value) in [("mercenaryBuild", kind.map(|own| own.map(ConfigValue::String))), ("mercenaryLevel", level.map(|own| own.map(ConfigValue::Number)))] {
            match value {
                Some(Some(value)) => drop(inputs.insert(name.into(), value)),
                Some(None) => drop(inputs.remove(name)),
                None => {}
            }
        }
        let set = match title {
            Some(title) => own.add_companion_set(title),
            None => match chosen {
                Some(id) => id,
                None => return Ok(()),
            },
        };
        own.companion.set = Some(set);
        own.dress_every_call(set);
        Ok(())
    })
}

/// What a caller gives the Mercenary to wear.
enum Worn {
    Nothing,
    Known(u32),
    New(Box<redux_core::Item>),
}

fn set_mercenary_item(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    let state = session.answer("get_mercenary")?;
    let set_id = whole(&state["itemSet"]["id"]).ok_or_else(|| failed(NO_CALL))?;
    if state["sharesItemSet"] == true {
        return Err(failed("your Mercenary wears your own item set; give it its own set first (set_mercenary new_item_set)"));
    }
    let set = session.build.item_sets.iter().find(|set| set.id == set_id).ok_or_else(|| failed("unknown item set id"))?.clone();
    let rows = state["slots"].as_array().map_or(&[][..], Vec::as_slice);
    let row = rows.iter().find(|row| row["slot"].is_string() && row["slot"] == params["slot"]);
    let row = row.ok_or_else(|| failed(format!("unknown Mercenary slot {}", text_of(&params["slot"]))))?;
    let key = row["slot"].as_str().unwrap_or_default().to_string();
    let worn = session.item_to_wear(params, &set, rows, row)?;
    session.mercenary_edit(|own| {
        let id = match worn {
            Worn::Nothing => 0,
            Worn::Known(id) => id,
            Worn::New(item) => {
                let id = item.id;
                own.build.items.insert(id, *item);
                own.build.item_order.push(id);
                id
            }
        };
        if let Some(set) = own.build.item_sets.iter_mut().find(|set| set.id == set_id) {
            set.slots.retain(|slot, held| *slot != key && (id == 0 || *held != id));
            if id != 0 {
                set.slots.insert(key, id);
            }
        }
        Ok(())
    })
}

impl Session {
    fn item_to_wear(&self, params: &Value, set: &ItemSet, rows: &[Value], row: &Value) -> Result<Worn> {
        let slot = row["slot"].as_str().unwrap_or_default();
        let state = crate::reads::ItemState::of(&self.engine, &self.known())?;
        let data = self.engine.words().items(self.game())?;
        let (mut item, known) = if let Some(text) = params["text"].as_str() {
            let item = redux_items::item::Item::from_raw(data, text);
            if item.base.is_none() {
                return Err(failed("could not parse item text (unrecognised base type or format)"));
            }
            (item, None)
        } else {
            let id = whole(&params["itemId"]).unwrap_or(0);
            if id == 0 {
                return Ok(Worn::Nothing);
            }
            let item = state.bench.items.get(&i64::from(id)).ok_or_else(|| failed("unknown item id"))?;
            if row["options"].as_array().is_some_and(|own| own.contains(&json!(id))) {
                return Ok(Worn::Known(id));
            }
            (item.clone(), Some(id))
        };
        if row["shown"] != true {
            return Err(failed(format!("{} has no socket for {slot}", text_of(&row["parent"]))));
        }
        if let Some(id) = known {
            if let Some(other) = rows.iter().find(|row| row["itemId"] == id) {
                return Err(failed(format!("{} is already in the Mercenary's {}", item.name, text_of(&other["slot"]))));
            }
            if self.is_worn(id) {
                return Err(failed(format!("{} is equipped on the character; unequip it first", item.name)));
            }
        }
        if row["parent"].is_null() {
            let slots = self.answer("get_mercenary")?["uniqueSlots"].take();
            let allowed: Vec<String> = slots.as_array().into_iter().flatten().filter_map(|own| own.as_str().map(str::to_string)).collect();
            if let Some(why) = crate::reads::why_not_worn(&item, slot.trim_end_matches(" Swap"), &allowed) {
                return Err(failed(why));
            }
        }
        if known.is_some() || !crate::reads::bench_wearing(&state.bench, set).takes(data, &item, slot) {
            return Err(failed(format!("{} does not fit the Mercenary's {slot}", item.name)));
        }
        let id = self.build.items.keys().max().map_or(1, |last| last + 1);
        item.id = Some(i64::from(id));
        Ok(Worn::New(Box::new(super::items::saved(&item, data)?)))
    }
}

fn add_skill(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    if !session.calls_mercenary()? {
        return Err(failed(NO_CALL));
    }
    let kind = session.mercenary_kind()?.ok_or_else(|| failed("choose a Mercenary type first; the type decides which skills it can use"))?;
    let key = text_of(&params["gemId"]);
    let gems = &session.engine.skills().gems_by_id;
    let named = || gems.values().find(|gem| gem.id.starts_with("Mercenary/") && !session.is_support(gem) && gem.name.eq_ignore_ascii_case(&key));
    let gem = session.mercenary_gem(&key, &kind.skills).or_else(named).filter(|gem| !session.is_support(gem));
    let gem = gem.ok_or_else(|| failed(format!("unknown Mercenary skill {key}; get_mercenary lists the skills its type can use")))?;
    if !kind.skills.contains(&gem.granted_effect_id) {
        return Err(failed(format!("the {} Mercenary cannot use {}", kind.name, gem.name)));
    }
    let own = session.skill_set()?.groups.iter().filter(|group| group.mercenary).flat_map(|group| &group.gems);
    if own.into_iter().any(|own| own.skill_id == gem.granted_effect_id) {
        return Err(failed(format!("your Mercenary already has {}", gem.name)));
    }
    let gem = plain_gem(gem);
    session.push_group(true, gem)
}

fn add_support(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    let place = session.mercenary_group(&params["group"])?;
    let gems = &session.skill_set()?.groups[place].gems;
    let skill = gems.iter().filter_map(|gem| session.effect_of(gem)).find(|own| !own.support).ok_or_else(|| failed("this Mercenary group has no skill"))?;
    let key = text_of(&params["gemId"]);
    let gem = session.mercenary_gem(&key, &skill.mercenary_supports).filter(|gem| session.is_support(gem) && skill.mercenary_supports.contains(&gem.granted_effect_id));
    let gem = gem.ok_or_else(|| failed(format!("{} cannot take {key}; get_mercenary lists its supports", skill.name)))?;
    if gems.iter().any(|own| own.skill_id == gem.granted_effect_id) {
        return Err(failed(format!("{} already has {}", skill.name, gem.name)));
    }
    let tier_of = gems.iter().rposition(|own| stem(&own.skill_id) == stem(&gem.granted_effect_id));
    let gem = plain_gem(gem);
    session.mercenary_edit(|own| {
        let gems = &mut own.groups_mut()?[place].gems;
        match tier_of {
            Some(at) => gems[at] = gem,
            None => gems.push(gem),
        }
        Ok(())
    })
}

fn remove_support(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    let group = session.mercenary_group(&params["group"])?;
    let gems = &session.skill_set()?.groups[group].gems;
    let at = place(&params["gemIndex"], gems.len()).ok_or_else(|| failed("unknown gem index"))?;
    if !session.effect_of(&gems[at]).is_some_and(|own| own.support) {
        return Err(failed(format!("gem {} is the skill; remove_mercenary_skill removes it", at + 1)));
    }
    session.mercenary_edit(|own| {
        own.groups_mut()?[group].gems.remove(at);
        Ok(())
    })
}

fn remove_skill(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    let place = session.mercenary_group(&params["group"])?;
    session.call("remove_socket_group", &json!({ "index": place + 1 }))?;
    session.answer("get_mercenary")
}

fn set_mercenary_group(session: &mut Session, params: &Value) -> Result<Value> {
    session.check_mercenary_game()?;
    let place = session.mercenary_group(&params["group"])?;
    session.mercenary_edit(|own| {
        if !params["enabled"].is_null() {
            own.groups_mut()?[place].enabled = params["enabled"] == true;
        }
        if params["main"] == true {
            own.set_main_group(place);
        }
        Ok(())
    })
}
