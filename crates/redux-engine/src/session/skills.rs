use redux_calc::Refit;
use redux_core::{Game, Gem, Result, SocketGroup};
use redux_data::{GemInfo, GrantedEffectDef};
use serde_json::{json, Map, Value};

use super::calcs::CALCS_SKILL;
use super::sets::listed;
use super::{calcs_input, failed, number, or_null, place, set_calcs_group, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("get_skills", |s, _| Ok(s.skills())),
    ("list_skill_sets", |s, _| {
        let (sets, active) = s.skill_set_list();
        Ok(json!({ "skillSets": sets, "activeSkillSet": active }))
    }),
    ("add_socket_group", add_group),
    ("remove_socket_group", remove_group),
    ("set_socket_group", set_group),
    ("set_main_skill", |s, p| {
        let index = s.group_place(&p["index"], &p["skill"])?;
        s.skill_edit(|own| {
            own.set_main_group(index);
            Ok(())
        })
    }),
    ("set_main_skill_options", set_skill_options),
    ("move_socket_group", move_group),
    ("add_gem", add_gem),
    ("set_gem", set_gem),
    ("remove_gem", |s, p| {
        let (group, gem) = s.gem_place(p, "gemIndex")?;
        s.group_edit(group, |own| {
            own.groups_mut()?[group].gems.remove(gem);
            Ok(())
        })
    }),
    ("move_gem", |s, p| {
        let (group, from) = s.gem_place(p, "from").map_err(|_| failed("bad from/to"))?;
        let gems = &s.skill_set()?.groups[group].gems;
        let held: Vec<usize> = socketed(gems).map(|(at, _)| at).collect();
        let to = place(&p["to"], held.len()).map(|to| held[to]).ok_or_else(|| failed("bad from/to"))?;
        s.group_edit(group, |own| {
            let gems = &mut own.groups_mut()?[group].gems;
            let gem = gems.remove(from);
            gems.insert(to, gem);
            Ok(())
        })
    }),
    ("set_imbued_support", set_imbued),
];

const SLOTS_WITH_GEMS: [(&str, &str); 13] = [
    ("Weapon 1", "Weapon 1"),
    ("Weapon 2", "Weapon 2"),
    ("Weapon 1 Swap", "Weapon 1 (Swap)"),
    ("Weapon 2 Swap", "Weapon 2 (Swap)"),
    ("Helmet", "Helmet"),
    ("Body Armour", "Body Armour"),
    ("Gloves", "Gloves"),
    ("Boots", "Boots"),
    ("Amulet", "Amulet"),
    ("Ring 1", "Ring 1"),
    ("Ring 2", "Ring 2"),
    ("Ring 3", "Ring 3"),
    ("Belt", "Belt"),
];
const FORM_ERROR: &str = "only a Talisman's default attack has forms to choose";


/// The gems of a group with their places. An imbued support is no gem in a socket.
pub(super) fn socketed(gems: &[Gem]) -> impl Iterator<Item = (usize, &Gem)> {
    gems.iter().enumerate().filter(|(_, gem)| !gem.imbued)
}

const THORNS_SKILLS: [&str; 3] = ["ScavengedPlatingPlayer", "SupportMorrigansInsight", "SupportCracklingBarrierPlayer"];

fn kept_number(group: &SocketGroup, name: &str) -> Option<u32> {
    group.unread.attrs.iter().find(|(own, _)| own == name).and_then(|(_, value)| value.parse().ok())
}

fn set_active(group: &mut SocketGroup, index: u32) {
    if kept_number(group, CALCS_SKILL).unwrap_or(1) == group.main_active_skill.max(1) {
        group.unread.attrs.retain(|(name, _)| name != CALCS_SKILL);
        group.unread.attrs.push((CALCS_SKILL.into(), index.to_string()));
    }
    group.main_active_skill = index;
}

pub(super) fn flag(value: &Value) -> Option<bool> {
    if value.is_null() { None } else { Some(value != &Value::Bool(false)) }
}

pub(super) fn natural_max(info: &GemInfo, effect: Option<&GrantedEffectDef>) -> u32 {
    let levels = effect.map_or(0, |effect| effect.levels.len() as u32);
    info.natural_max_level.unwrap_or(if levels > 20 { levels - 20 } else if levels >= 3 { 3 } else { 1 })
}

fn usable_level(info: &GemInfo, effect: Option<&GrantedEffectDef>, character: u32) -> u32 {
    let fits = |level: &u32| effect.and_then(|effect| effect.levels.get(level)).is_some_and(|row| row.level_requirement <= character);
    (1..=natural_max(info, effect)).rev().find(fits).unwrap_or(1)
}

impl Session {
    /// Thorns and exploding enemies have a group of their own for as long as something gives them.
    pub(super) fn settle_reactions(&mut self) -> Result<()> {
        let poe2 = self.game() == Game::Poe2;
        let explosions = self.engine.explosion_sources(&self.build);
        let own_thorns = |group: &SocketGroup| {
            group.source.as_deref() != Some("Thorns") && group.enabled && group.gems.iter().any(|gem| gem.enabled && THORNS_SKILLS.contains(&gem.skill_id.as_str()))
        };
        let thorns = poe2 && (self.engine.deals_thorns()? || self.skill_set()?.groups.iter().any(own_thorns));
        let before = self.skill_set()?.groups.iter().map(|group| (group.source.clone(), group.gems.len())).collect::<Vec<_>>();
        for (source, label, skill, count) in [("Explode", "On Kill Monster Explosion", "EnemyExplode", explosions), ("Thorns", "Thorns", "ThornsPlayer", usize::from(thorns))] {
            let place = self.skill_set()?.groups.iter().position(|group| group.source.as_deref() == Some(source));
            match place {
                Some(index) if count == 0 => self.drop_group(index)?,
                None if count == 0 => {}
                _ => {
                    let groups = self.groups_mut()?;
                    let index = place.unwrap_or_else(|| {
                        let known = SocketGroup { label: label.into(), source: Some(source.into()), enabled: true, main_active_skill: 1, ..Default::default() };
                        groups.push(known);
                        groups.len() - 1
                    });
                    let gem = Gem { skill_id: skill.into(), level: 1, count: 1, enabled: true, enable_global: [true; 2], ..Default::default() };
                    groups[index].gems.resize(count, gem);
                }
            }
        }
        let after = self.skill_set()?.groups.iter().map(|group| (group.source.clone(), group.gems.len()));
        if after.eq(before) {
            return Ok(());
        }
        self.engine.set_build(self.build.clone())
    }

    fn drop_group(&mut self, index: usize) -> Result<()> {
        let (main, calcs) = (self.build.main_group_index(), calcs_input(&self.build, "skill_number").map_or(0, |own| (own as usize).saturating_sub(1)));
        let groups = self.groups_mut()?;
        groups.remove(index);
        let last = groups.len().saturating_sub(1);
        let moved = |own: usize| if own > index { own - 1 } else { own }.min(last);
        self.build.main_socket_group = moved(main) as u32 + 1;
        set_calcs_group(&mut self.build, moved(calcs));
        Ok(())
    }

    pub(super) fn effect_of(&self, gem: &Gem) -> Option<&GrantedEffectDef> {
        self.engine.skills().resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)
    }

    pub(super) fn info_of(&self, gem: &Gem) -> Option<&GemInfo> {
        let skills = self.engine.skills();
        skills.gem_for_variant(gem.variant_id.as_deref(), &gem.skill_id).or_else(|| skills.gem_for_effect(&gem.gem_id, &self.effect_of(gem)?.id))
    }

    /// A gem saved under an older name takes the name it has in the game data.
    pub(super) fn name_gems(&mut self) {
        let mut sets = std::mem::take(&mut self.build.skill_sets);
        for gem in sets.iter_mut().flat_map(|set| &mut set.groups).flat_map(|group| &mut group.gems).filter(|gem| !gem.gem_id.is_empty()) {
            if gem.name_spec.starts_with("Companion:") || gem.name_spec.starts_with("Spectre:") {
                continue;
            }
            let older = ["Fire", "Cold", "Lightning"].iter().find_map(|element| gem.gem_id.strip_suffix(&format!("SupportGem{element}Penetration")));
            if let Some(path) = older.filter(|_| self.build.game == Game::Poe2) {
                gem.gem_id = format!("{path}SupportGemElementalPenetration");
                (gem.skill_id, gem.variant_id) = Default::default();
            }
            if !self.engine.skills().effects.contains_key(&gem.skill_id) {
                if let Some(own) = self.info_of(gem).cloned() {
                    (gem.gem_id, gem.skill_id, gem.variant_id) = (own.game_id, own.granted_effect_id, own.variant_id);
                }
            }
            let known = self.engine.skills().gem_for_variant(gem.variant_id.as_deref(), &gem.skill_id);
            let known = known.or_else(|| self.info_of(gem).filter(|own| gem.variant_id.is_none() || own.variant_id == gem.variant_id));
            if let Some(name) = known.map(|own| own.name.clone()) {
                // A spectre's own name fills the gap.
                if !name.contains("{0}") {
                    gem.name_spec = name;
                }
            }
        }
        self.build.skill_sets = sets;
    }

    pub(super) fn set_main_group(&mut self, index: usize) {
        if calcs_input(&self.build, "skill_number").unwrap_or(1.0) as usize == self.build.main_group_index() + 1 {
            set_calcs_group(&mut self.build, index);
        }
        self.remember_main();
        self.build.main_socket_group = index as u32 + 1;
        self.remember_main();
    }

    pub(super) fn group_place(&self, index: &Value, skill: &Value) -> Result<usize> {
        let groups = &self.skill_set()?.groups;
        if number(index).is_none() && !skill.is_null() {
            let name = skill.as_str().unwrap_or_default().trim();
            if let Some(found) = self.engine.group_with_skill(&self.build, name) {
                return Ok(found as usize - 1);
            }
            let named = groups.iter().position(|group| !name.is_empty() && self.group_name(group).eq_ignore_ascii_case(name));
            let labels: Vec<String> = groups.iter().enumerate().map(|(index, group)| format!("{}: {}", index + 1, self.group_name(group))).collect();
            return named.ok_or_else(|| failed(format!("no socket group with skill {name}; groups: {}", labels.join(", "))));
        }
        place(index, groups.len()).ok_or_else(|| failed(format!("unknown socket group index {index}")))
    }

    fn gem_place(&self, params: &Value, key: &str) -> Result<(usize, usize)> {
        let group = self.group_place(&params["groupIndex"], &Value::Null)?;
        let mut gems = socketed(&self.skill_set()?.groups[group].gems).map(|(at, _)| at);
        let index = whole(&params[key]).and_then(|index| index.checked_sub(1)).and_then(|index| gems.nth(index as usize));
        Ok((group, index.ok_or_else(|| failed("unknown gem index"))?))
    }

    pub(super) fn skill_edit(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Value> {
        self.edit(change)?;
        Ok(self.skills())
    }

    /// An edit to one group, whose weapon sets are then checked again.
    fn group_edit(&mut self, index: usize, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Value> {
        self.skill_edit(|own| {
            change(own)?;
            own.refit = own.skill_set()?.groups.get(index).map_or(Refit::InUse, |group| Refit::Group(group.id));
            Ok(())
        })
    }

    fn group_name(&self, group: &SocketGroup) -> String {
        if !group.label.is_empty() {
            return group.label.clone();
        }
        let named = |gem: &Gem| {
            let effect = self.effect_of(gem).filter(|effect| !effect.support && gem.enabled)?;
            let own_name = ["Companion:", "Spectre:"].iter().any(|kind| effect.name.starts_with(kind));
            Some(if own_name { gem.name_spec.clone() } else { self.info_of(gem).map_or_else(|| effect.name.clone(), |info| info.name.clone()) })
        };
        let names: Vec<String> = group.gems.iter().filter_map(named).collect();
        if names.is_empty() { "<No active skills>".into() } else { names.join(", ") }
    }

    /// The gem a caller means, by its id, its skill or its name.
    fn wanted_gem(&self, params: &Value) -> Result<Option<&GemInfo>> {
        let skills = self.engine.skills();
        if let Some(id) = params["gemId"].as_str() {
            return skills.gems_by_id.get(id).map(Some).ok_or_else(|| failed(format!("No gem matches {id}. list_gems gives the ids.")));
        }
        if let Some(id) = params["skillId"].as_str() {
            return Ok(skills.gem_for_effect("", id));
        }
        let Some(name) = params["nameSpec"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { return Ok(None) };
        self.named_gem(name, false).map(Some)
    }

    pub(super) fn become_gem(&self, gem: &mut Gem, info: &GemInfo) {
        gem.gem_id = if info.game_id.is_empty() { info.id.clone() } else { info.game_id.clone() };
        gem.variant_id.clone_from(&info.variant_id);
        gem.skill_id.clone_from(&info.granted_effect_id);
        if !["Companion:", "Spectre:"].iter().any(|kind| gem.name_spec.starts_with(kind)) {
            gem.name_spec.clone_from(&info.name);
        }
    }

    pub(super) fn check_level(&self, gem: &mut Gem) {
        let Some(effect) = self.effect_of(gem).filter(|effect| !effect.levels.is_empty() && !effect.levels.contains_key(&gem.level)) else { return };
        let last = (1..).take_while(|level| effect.levels.contains_key(level)).last().unwrap_or(0);
        gem.level = gem.level.clamp(1, last.max(1));
        if !effect.levels.contains_key(&gem.level) {
            let natural = self.info_of(gem).map(|info| natural_max(info, Some(effect))).filter(|level| effect.levels.contains_key(level));
            gem.level = natural.or_else(|| effect.levels.keys().min().copied()).unwrap_or(1);
        }
    }

    /// Why a strict caller cannot have this gem.
    fn check_strictly(&self, params: &Value, gem: &Gem) -> std::result::Result<(), String> {
        if params["strict"] != true {
            return Ok(());
        }
        let Some((info, effect)) = self.info_of(gem).zip(self.effect_of(gem)) else {
            return Err(format!("No gem matches {}. list_gems gives the ids.", gem.name_spec));
        };
        let most = natural_max(info, Some(effect)) + u32::from(gem.corrupted);
        if let Some(level) = number(&params["level"]).filter(|level| *level > f64::from(most)) {
            return Err(format!("{} goes to level {most} at most, not {level}.", info.name));
        }
        let finest = if self.game() == Game::Poe1 && gem.corrupted { 23 } else { 20 };
        if let Some(quality) = number(&params["quality"]).filter(|own| *own < 0.0 || *own > f64::from(finest)) {
            return Err(format!("Quality must be 0 to {finest}, not {quality}."));
        }
        let (needed, own) = (effect.levels.get(&gem.level).map_or(0, |row| row.level_requirement), self.build.level);
        if needed > own {
            return Err(format!("{} requires character level {needed} (gem level {}), but the build is level {own}. Use list_gems or list_valid_supports for gems obtainable at level {own}, or call set_level first.", info.name, gem.level));
        }
        Ok(())
    }

    fn can_corrupt(&self, group: &SocketGroup, gem: &Gem) -> bool {
        let granted = group.source.is_some() && group.gems.first().is_some_and(|first| std::ptr::eq(first, gem));
        let usable = |effect: &GrantedEffectDef| !effect.support && !effect.hidden && !effect.from_item && !effect.from_tree;
        self.game() == Game::Poe2 && !granted && self.effect_of(gem).is_some_and(usable)
    }

    fn put_in_slot(&mut self, group: usize, slot: &Value) -> Result<()> {
        let name = if slot.as_str().is_none_or(str::is_empty) { None } else { Some(self.slot_name(slot)?) };
        let poe1 = self.game() == Game::Poe1;
        let groups = self.groups_mut()?;
        if groups[group].slot == name {
            return Ok(());
        }
        if groups[group].source.is_some() {
            return Err(failed("this group is granted by an item; its slot follows the item"));
        }
        if let Some(name) = name.as_deref().filter(|name| poe1 && !SLOTS_WITH_GEMS.iter().any(|(slot, _)| slot == name)) {
            return Err(failed(format!("{name} cannot hold socketed gems")));
        }
        let taken = name.is_none() || groups.iter().any(|own| own.slot == name && own.gems.iter().any(|gem| gem.imbued));
        if taken {
            groups[group].gems.retain(|gem| !gem.imbued);
        }
        groups[group].slot = name;
        Ok(())
    }

    fn choose_weapon_sets(&mut self, group: usize, wanted: &Value) -> Result<()> {
        let count = self.weapon_set_count();
        if self.game() == Game::Poe1 {
            return Err(failed("this skill has no weapon sets to choose"));
        }
        let own = &self.skill_set()?.groups[group];
        if own.source.is_some() && Self::set_of_slot(own.slot.as_deref()).is_some() {
            return Err(failed("this skill comes from a weapon and only works in that weapon's set"));
        }
        let mut excluded = [true; 3];
        for set in wanted.as_array().into_iter().flatten() {
            let index = place(set, count as usize).ok_or_else(|| failed(format!("unknown weapon set {set}")))?;
            excluded[index] = false;
        }
        if excluded == [true; 3] {
            return Err(failed("a skill needs at least one weapon set"));
        }
        if count < 3 {
            excluded[2] = own.excluded_weapon_sets[2];
        }
        let before = self.build.clone();
        self.refit = Refit::Group(own.id);
        self.groups_mut()?[group].excluded_weapon_sets = excluded;
        self.follow_from(&before);
        let settled = self.skill_set()?.groups.get(group).map(|own| own.excluded_weapon_sets).unwrap_or_default();
        if settled == [false; 3] && excluded != settled {
            return Err(failed("this skill reserves Spirit in every weapon set, so it stays in all of them"));
        }
        match (0..count as usize).find(|&set| !excluded[set] && settled[set]) {
            Some(set) => Err(failed(format!("this skill cannot be used with the weapons in set {}", set + 1))),
            None => Ok(()),
        }
    }

    fn choose_form(&mut self, group: usize, wanted: &Value) -> Result<()> {
        let forms = self.attack_forms(&self.skill_set()?.groups[group]).ok_or_else(|| failed(FORM_ERROR))?;
        let wanted = wanted.as_str().unwrap_or_default();
        let Some((id, name, on)) = forms.iter().find(|(id, name, _)| id == wanted || name.eq_ignore_ascii_case(wanted)) else {
            let names: Vec<&str> = forms.iter().map(|(_, name, _)| name.as_str()).collect();
            return Err(failed(format!("unknown attack form {wanted}; choose {}", names.join(", "))));
        };
        if *on {
            return Ok(());
        }
        let own = &mut self.groups_mut()?[group];
        let Some(gem) = own.gems.first_mut() else { return Ok(()) };
        *gem = Gem {
            skill_id: id.clone(),
            name_spec: name.clone(),
            level: gem.level,
            quality: gem.quality,
            enabled: true,
            count: 1,
            enable_global: [true; 2],
            ..Default::default()
        };
        own.unread.attrs.retain(|(name, _)| name != CALCS_SKILL);
        own.main_active_skill = 1;
        Ok(())
    }

    fn attack_forms(&self, group: &SocketGroup) -> Option<Vec<(String, String, bool)>> {
        let first = group.gems.first().filter(|_| group.source.as_deref() == Some("Default Attack"))?;
        let skills = self.engine.skills();
        let form = |id: &&str| {
            let effect = skills.effects.get(*id)?;
            let name = skills.gem_for_effect("", id).map_or(&effect.name, |info| &info.name);
            Some((id.to_string(), name.clone(), first.skill_id == *id))
        };
        let forms: Vec<_> = redux_calc::gear_state::SHAPESHIFT_ATTACKS.iter().filter_map(form).collect();
        forms.iter().any(|(_, _, on)| *on).then_some(forms)
    }

    fn gem_view(&self, group: &SocketGroup, index: usize, gem: &Gem) -> Value {
        let (effect, info) = (self.effect_of(gem), self.info_of(gem));
        let skills = self.engine.skills();
        let color = effect.map(|effect| effect.color as usize);
        let shades = ["^xE05030", "^x70FF70", "^x7070FF"];
        let effects: Vec<&GrantedEffectDef> = match info {
            Some(info) => info.displayed_effect_ids().into_iter().filter_map(|id| skills.effects.get(id)).collect(),
            None => effect.into_iter().collect(),
        };
        let generated = self.game() == Game::Poe2 && index == 0 && group.source.is_some();
        let counts = |(at, own): (usize, &&GrantedEffectDef)| !own.support && !own.hidden && (!own.has_global_effect() || gem.enable_global.get(at).copied().unwrap_or(false));
        let globals: Vec<Value> = effects.iter().take(2).enumerate().filter(|(_, own)| !own.support).map(|(at, own)| json!({ "index": at + 1, "name": own.name, "enabled": gem.enable_global[at] })).collect();
        let vaal = self.game() == Game::Poe1 && info.is_some_and(|info| info.is_vaal) && !globals.is_empty();
        json!({
            "index": index + 1,
            "nameSpec": gem.name_spec,
            "name": info.map(|info| info.name.as_str()).or(Some(gem.name_spec.as_str()).filter(|name| !name.is_empty())).or(effect.map(|effect| effect.name.as_str())),
            "gemId": info.filter(|_| !generated && !gem.gem_id.is_empty()).map(|info| &info.id),
            "skillId": Some(&gem.skill_id).filter(|id| !id.is_empty()),
            "level": gem.level,
            "levelCap": null,
            "maxLevel": info.map_or(20, |info| natural_max(info, effect)),
            "quality": gem.quality,
            "enabled": gem.enabled,
            "support": info.is_some() && effect.is_some_and(|effect| effect.support),
            "color": color.map_or("^8", |color| shades.get(color.wrapping_sub(1)).copied().unwrap_or("^xC8C8C8")),
            "socketColour": color.filter(|_| info.is_some()).and_then(|color| ["R", "G", "B", "W"].get(color.wrapping_sub(1)).copied()),
            "count": gem.count,
            "countable": !generated && effects.iter().enumerate().any(counts),
            "globalEffects": if vaal { json!(globals) } else { Value::Null },
            "corrupted": gem.corrupted,
            "corruptLevel": gem.corrupt_level,
            "corruptible": self.can_corrupt(group, gem),
            "errMsg": if effect.is_none() && !gem.name_spec.is_empty() { self.named_gem(&gem.name_spec, group.mercenary).err().map(|e| e.to_string().trim_start_matches("invalid data: ").to_string()) } else { None },
        })
    }

    fn granted_by(&self, group: &SocketGroup) -> Value {
        let Some(source) = &group.source else { return Value::Null };
        let item = |id: u32| self.build.items.get(&id).map(redux_calc::shown_name);
        if source == "Default Attack" {
            let weapon = group.slot.as_deref().and_then(|slot| self.build.active_item_set_ref()?.slots.get(slot)).and_then(|&id| item(id));
            let title = weapon.map(|name| name.split(", ").next().unwrap_or_default().to_string());
            return json!({ "kind": "attack", "item": title, "node": null, "slot": group.slot, "source": source, "sources": null });
        }
        let named = source.strip_prefix("Item:").and_then(|own| own.split_once(':'));
        let item = named.map(|(id, name)| id.parse().ok().and_then(item).unwrap_or_else(|| name.into()));
        let node = source.strip_prefix("Tree:").and_then(|id| self.tree().node_by_id(id.parse().ok()?)).map(|node| &node.name);
        let kind = if item.is_some() { "item" } else if node.is_some() { "node" } else { "mechanic" };
        json!({ "kind": kind, "item": item, "node": node, "slot": group.slot, "source": source, "sources": if kind == "mechanic" { json!([]) } else { Value::Null } })
    }

    fn weapon_sets_of(&self, group: &SocketGroup) -> Value {
        if self.game() == Game::Poe1 || group.mercenary {
            return Value::Null;
        }
        let locked = group.source.is_some() && Self::set_of_slot(group.slot.as_deref()).is_some();
        let sets = (0..self.weapon_set_count() as usize).map(|set| {
            let on = !group.excluded_weapon_sets[set];
            json!({ "set": set + 1, "on": on, "usable": on || !locked })
        });
        json!({ "sets": sets.collect::<Vec<_>>(), "lock": if locked { Some("item") } else { None } })
    }

    fn imbued_of(&self, group: &SocketGroup, groups: &[SocketGroup]) -> Value {
        if self.game() == Game::Poe2 || group.source.is_some() {
            return Value::Null;
        }
        let own = group.gems.iter().find(|gem| gem.imbued);
        let info = own.and_then(|gem| self.info_of(gem));
        let color = own.and_then(|gem| self.effect_of(gem)).map(|effect| ["^xE05030", "^x70FF70", "^x7070FF"].get(usize::from(effect.color).wrapping_sub(1)).copied().unwrap_or("^xC8C8C8"));
        let taken = groups.iter().any(|other| other.slot == group.slot && other.gems.iter().any(|gem| gem.imbued));
        json!({
            "name": info.map(|info| &info.name).or(own.map(|gem| &gem.name_spec)),
            "gemId": info.map(|info| &info.id),
            "color": color,
            "editable": group.slot.is_some() && (!taken || own.is_some()),
        })
    }

    fn weapon_set_mains(&self) -> Value {
        let count = self.weapon_set_count();
        let Some(set) = self.build.active_item_set_ref() else { return Value::Null };
        let filled = |(slot, id): (&String, &u32)| *id != 0 && Self::set_of_slot(Some(slot)).is_some_and(|set| set > 1);
        if count < 3 && !set.slots.iter().any(filled) {
            return Value::Null;
        }
        let main = self.build.main_group_index();
        let sets = (1..=count).map(|own| {
            let current = (own == set.weapon_set && self.usable_in(main, own)).then_some(main);
            json!({ "set": own, "group": current.or_else(|| self.main_for(own)).map(|index| index + 1) })
        });
        json!({ "active": set.weapon_set, "sets": sets.collect::<Vec<_>>() })
    }

    fn skill_set_list(&self) -> (Value, u32) {
        listed(self.build.skill_sets.iter().map(|set| (set.id, set.title.as_deref())), self.build.active_skill_set)
    }

    fn skills(&self) -> Value {
        let groups = self.skill_set().map_or(&[][..], |set| &set.groups);
        let first_skill = |group: &SocketGroup| group.gems.iter().find(|gem| self.effect_of(gem).is_some_and(|effect| !effect.support)).and_then(|gem| self.info_of(gem)).map(|info| info.name.clone());
        let mut answer: Vec<Map<String, Value>> = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            let gems: Vec<Value> = socketed(&group.gems).enumerate().map(|(index, (_, gem))| self.gem_view(group, index, gem)).collect();
            let open_set = self.build.active_item_set_ref().map_or(1, |set| set.weapon_set);
            let in_hand = self.game() == Game::Poe2 || Self::set_of_slot(group.slot.as_deref()).is_none_or(|set| set == open_set);
            let runs = index == self.build.main_group_index() || group.enabled && in_hand;
            let active = redux_calc::active_skills_of(group, self.engine.skills());
            let skills: Vec<Value> = active.iter().filter(|_| runs).enumerate().map(|(at, (_, effect))| json!({ "index": at + 1, "name": effect.name.replace(": {0}", "").trim() })).collect();
            let forms = self.attack_forms(group).map(|forms| forms.into_iter().map(|(id, name, on)| json!({ "skillId": id, "name": name, "on": on })).collect::<Vec<_>>());
            let view = json!({
                "index": index + 1,
                "label": group.label,
                "displayLabel": self.group_name(group),
                "enabled": group.enabled,
                "includeInFullDPS": group.include_in_full_dps,
                "slot": group.slot,
                "slotEnabled": in_hand,
                "itemSockets": null,
                "imbued": self.imbued_of(group, groups),
                "source": group.source,
                "groupCount": group.source.as_ref().map(|_| group.group_count.unwrap_or(1).max(1)),
                "grantedBy": self.granted_by(group),
                "mercenary": group.mercenary,
                "weaponSets": self.weapon_sets_of(group),
                "attackForms": forms,
                "mainActiveSkill": group.main_active_skill,
                "gems": gems,
                "skills": skills,
                "isMainSkill": index == self.build.main_group_index(),
            });
            answer.extend(if let Value::Object(view) = view { Some(view) } else { None });
        }
        for (index, group) in groups.iter().enumerate() {
            let granted = group.source.as_deref().is_some_and(|source| source.starts_with("Item:"));
            let Some(name) = first_skill(group).filter(|_| granted) else { continue };
            if let Some(twin) = groups.iter().position(|other| other.source.is_none() && first_skill(other).as_ref() == Some(&name)) {
                answer[index].insert("duplicateOf".into(), json!(twin + 1));
                answer[twin].insert("grantedCopy".into(), json!(index + 1));
            }
        }
        let (sets, active) = self.skill_set_list();
        let item_in = |slot: &str| self.build.active_item_set_ref().and_then(|set| self.build.items.get(set.slots.get(slot)?)).map(redux_calc::shown_name);
        let slots = (self.game() == Game::Poe1).then(|| SLOTS_WITH_GEMS.map(|(slot, label)| json!({ "slot": slot, "label": label, "item": item_in(slot) })));
        json!({
            "socketGroups": answer,
            "mainSocketGroup": self.build.main_socket_group,
            "skillSets": sets,
            "activeSkillSet": active,
            "socketSlots": or_null(slots.map(|slots| slots.to_vec())),
            "weaponSetMains": self.weapon_set_mains(),
        })
    }
}

fn add_group(session: &mut Session, params: &Value) -> Result<Value> {
    session.edit(|own| {
        let ids = own.build.skill_sets.iter().flat_map(|set| set.groups.iter().chain(&set.removed_groups)).map(|group| group.id);
        let id = ids.max().map_or(1, |last| last + 1);
        let label = params["label"].as_str().unwrap_or_default().to_string();
        let groups = own.groups_mut()?;
        groups.push(SocketGroup { id, label, enabled: true, main_active_skill: 1, ..Default::default() });
        let index = groups.len() - 1;
        let punch = |group: &SocketGroup| group.source.as_deref() == Some("Default Attack") && matches!(&group.gems[..], [gem] if gem.skill_id == "MeleeUnarmedPlayer");
        let takes_over = index == 1 && punch(&groups[0]);
        if !params["slot"].is_null() {
            own.put_in_slot(index, &params["slot"])?;
        }
        if takes_over || own.build.main_socket_group == 0 {
            own.build.main_socket_group = index as u32 + 1;
        }
        Ok(())
    })?;
    let mut answer = session.skills();
    answer["ok"] = json!(true);
    answer["groupIndex"] = json!(session.skill_set()?.groups.len());
    Ok(answer)
}

fn remove_group(session: &mut Session, params: &Value) -> Result<Value> {
    let index = session.group_place(&params["index"], &params["skill"])?;
    if session.skill_set()?.groups[index].source.is_some() {
        return Err(failed(format!("socket group {} is granted by an item; unequip the item instead", index + 1)));
    }
    session.skill_edit(|own| {
        let groups = own.groups_mut()?;
        groups.remove(index);
        let left = groups.len() as u32;
        let main = own.build.main_socket_group;
        own.build.main_socket_group = (if main > index as u32 + 1 { main - 1 } else { main }).min(left.max(1));
        let calcs = calcs_input(&own.build, "skill_number").map_or(1, |own| own as usize);
        if calcs > index + 1 {
            set_calcs_group(&mut own.build, calcs - 2);
        }
        Ok(())
    })
}

fn set_group(session: &mut Session, params: &Value) -> Result<Value> {
    let index = session.group_place(&params["index"], &params["skill"])?;
    session.group_edit(index, |own| {
        if !params["attackForm"].is_null() {
            own.choose_form(index, &params["attackForm"])?;
        }
        let group = &mut own.groups_mut()?[index];
        if let Some(enabled) = flag(&params["enabled"]) {
            group.enabled = enabled;
        }
        if let Some(full) = flag(&params["includeInFullDPS"]) {
            group.include_in_full_dps = full;
        }
        if let Some(label) = params["label"].as_str() {
            group.label = label.into();
        }
        if let Some(active) = whole(&params["mainActiveSkill"]) {
            set_active(group, active);
        }
        if let Some(count) = number(&params["groupCount"]) {
            group.group_count = Some(count.max(1.0) as u32);
        }
        if params.get("slot").is_some() {
            own.put_in_slot(index, &params["slot"])?;
        }
        if !params["weaponSets"].is_null() {
            own.choose_weapon_sets(index, &params["weaponSets"])?;
        }
        Ok(())
    })
}

fn move_group(session: &mut Session, params: &Value) -> Result<Value> {
    let count = session.skill_set()?.groups.len();
    let places = place(&params["from"], count).zip(place(&params["to"], count));
    let (from, to) = places.ok_or_else(|| failed("bad from/to"))?;
    session.skill_edit(|own| {
        let groups = own.groups_mut()?;
        let group = groups.remove(from);
        groups.insert(to, group);
        let moved = |index: usize| match index {
            _ if index == from => to,
            _ if from < index && to >= index => index - 1,
            _ if from > index && to <= index => index + 1,
            _ => index,
        };
        own.build.main_socket_group = moved((own.build.main_socket_group as usize).saturating_sub(1)) as u32 + 1;
        if let Some(calcs) = calcs_input(&own.build, "skill_number") {
            set_calcs_group(&mut own.build, moved((calcs as usize).saturating_sub(1)));
        }
        Ok(())
    })
}

fn add_gem(session: &mut Session, params: &Value) -> Result<Value> {
    if params["groupIndex"].is_null() || ["gemId", "skillId", "nameSpec"].iter().all(|key| params[*key].is_null()) {
        return Err(failed("params.groupIndex and params.gemId (or skillId/nameSpec) are required"));
    }
    let group = session.group_place(&params["groupIndex"], &Value::Null)?;
    // A gem that nothing names stays in the group, so the user can correct it.
    let by_name = params["gemId"].is_null() && params["skillId"].is_null() && params["strict"] != true;
    let info = if by_name { session.wanted_gem(params).unwrap_or_default() } else { session.wanted_gem(params)? };
    let usual = |name: &str| session.build.unread.get("Skills").and_then(|own| own.attrs.iter().find(|(own, _)| own == name)).map(|(_, value)| value.as_str());
    let usual_quality = usual("defaultGemQuality").and_then(|value| value.parse::<f64>().ok()).unwrap_or(0.0).clamp(0.0, 23.0) as u32;
    let mut gem = Gem {
        skill_id: params["skillId"].as_str().unwrap_or_default().into(),
        name_spec: params["nameSpec"].as_str().unwrap_or_default().into(),
        level: 1,
        quality: whole(&params["quality"]).unwrap_or(usual_quality),
        count: 1,
        enabled: true,
        enable_global: [true; 2],
        ..Default::default()
    };
    if let Some(info) = info {
        session.become_gem(&mut gem, info);
        gem.level = usable_level(info, session.engine.skills().effects.get(&info.granted_effect_id), session.build.level);
    }
    if let Some(level) = whole(&params["level"]) {
        gem.level = level;
    }
    session.check_level(&mut gem);
    session.check_strictly(params, &gem).map_err(|why| failed(format!("Nothing was added. {why}")))?;
    session.group_edit(group, |own| {
        own.groups_mut()?[group].gems.push(gem);
        Ok(())
    })
}

fn set_gem(session: &mut Session, params: &Value) -> Result<Value> {
    if params["groupIndex"].is_null() || params["gemIndex"].is_null() {
        return Err(failed("params.groupIndex and params.gemIndex are required"));
    }
    let (group, index) = session.gem_place(params, "gemIndex")?;
    let own_group = &session.skill_set()?.groups[group];
    let mut gem = own_group.gems[index].clone();
    let changes = |key: &str| !params[key].is_null();
    if (changes("level") || changes("quality")) && index == 0 && own_group.source.is_some() {
        let by = session.granted_by(own_group);
        let from = by["item"].as_str().or(by["node"].as_str()).unwrap_or("its source");
        let name = if gem.name_spec.is_empty() { "This skill" } else { &gem.name_spec };
        return Err(failed(format!("{name} comes from {from}, which sets its level and quality.")));
    }
    if changes("corrupted") || changes("corruptLevel") {
        if !session.can_corrupt(own_group, &own_group.gems[index]) {
            let poe2 = session.game() == Game::Poe2;
            return Err(failed(if poe2 { "only an active skill gem you socketed can be corrupted" } else { "gem corruption is a PoE2 option" }));
        }
        let level = number(&params["corruptLevel"]);
        if changes("corruptLevel") && !level.is_some_and(|level| [-1.0, 0.0, 1.0].contains(&level)) {
            return Err(failed("corruptLevel must be -1, 0 or 1"));
        }
        gem.corrupted = params["corrupted"].as_bool().unwrap_or(level != Some(0.0) || gem.corrupted);
        gem.corrupt_level = if gem.corrupted { level.map_or(gem.corrupt_level, |level| level as i32) } else { 0 };
    }
    if let Some(level) = number(&params["level"]) {
        gem.level = level.max(0.0) as u32;
    }
    if let Some(quality) = number(&params["quality"]) {
        gem.quality = quality.max(0.0) as u32;
    }
    if let Some(enabled) = flag(&params["enabled"]) {
        gem.enabled = enabled;
    }
    for (at, key) in ["enableGlobal1", "enableGlobal2"].into_iter().enumerate() {
        if let Some(on) = params[key].as_bool() {
            gem.enable_global[at] = on;
        }
    }
    if changes("count") {
        gem.count = number(&params["count"]).unwrap_or(1.0).max(0.0) as u32;
    }
    let by_name = changes("nameSpec") && gem.gem_id.is_empty();
    if changes("gemId") || by_name {
        let old = session.info_of(&own_group.gems[index]).map(|info| natural_max(info, session.effect_of(&own_group.gems[index])));
        if let Some(info) = session.wanted_gem(params)? {
            session.become_gem(&mut gem, info);
            let new = natural_max(info, session.engine.skills().effects.get(&info.granted_effect_id));
            if old.is_some_and(|old| old != new) {
                gem.level = new;
            }
        }
    }
    session.check_level(&mut gem);
    session.check_strictly(params, &gem).map_err(|why| failed(format!("The gem was not changed. {why}")))?;
    session.group_edit(group, |own| {
        own.groups_mut()?[group].gems[index] = gem;
        Ok(())
    })
}

fn set_skill_options(session: &mut Session, params: &Value) -> Result<Value> {
    let index = if params["groupIndex"].is_null() { session.build.main_group_index() } else { session.group_place(&params["groupIndex"], &Value::Null)? };
    let item_set = whole(&params["minionItemSet"]);
    if item_set.is_some_and(|id| !session.build.item_sets.iter().any(|set| set.id == id)) {
        return Err(failed(format!("no item set {}", params["minionItemSet"])));
    }
    session.group_edit(index, |own| {
        let mut group = own.skill_set()?.groups.get(index).cloned().ok_or_else(|| failed("this build has no skills"))?;
        if let Some(active) = whole(&params["mainActiveSkill"]) {
            set_active(&mut group, active);
        }
        if params.get("triggerSource").is_some() {
            group.unread.attrs.retain(|(name, _)| name != "triggerSource");
            if let Some(source) = params["triggerSource"].as_str().filter(|source| !source.is_empty()) {
                group.unread.attrs.push(("triggerSource".into(), source.into()));
            }
        }
        let active = redux_calc::active_skills_of(&group, own.engine.skills());
        let chosen = active.get(group.main_active_skill.saturating_sub(1) as usize).map(|(gem, effect)| (*gem, effect.id.clone(), effect.extra_stat_sets.len() + 1, effect.name.clone(), effect.parts_dps_mult.len()));
        if let Some((at, effect, stat_sets, name, _)) = chosen {
            let gem = &mut group.gems[at];
            if let Some(part) = whole(&params["part"]) {
                gem.skill_part = Some(part);
            }
            if !params["statSet"].is_null() {
                let set = place(&params["statSet"], stat_sets).ok_or_else(|| failed(format!("stat set must be a whole number from 1 to {stat_sets} for {name}")))?;
                gem.stat_sets.retain(|(own, _)| *own != effect);
                gem.stat_sets.push((effect, set as u32 + 1));
            }
            if let Some(stages) = whole(&params["stageCount"]) {
                gem.skill_stage_count = Some(stages);
            }
            if let Some(mines) = whole(&params["mineCount"]) {
                gem.skill_mine_count = Some(mines);
            }
            if let Some(minion) = params["minionId"].as_str() {
                gem.skill_minion = Some(minion.into());
            }
            if let Some(skill) = whole(&params["minionSkill"]) {
                gem.skill_minion_skill = Some(skill);
            }
            if item_set.is_some() {
                gem.skill_minion_item_set = item_set;
            }
        }
        own.groups_mut()?[index] = group;
        Ok(())
    })
}

fn set_imbued(session: &mut Session, params: &Value) -> Result<Value> {
    if session.game() == Game::Poe2 {
        return Err(failed("imbued supports are a PoE1 mechanic"));
    }
    let index = session.group_place(&params["index"], &params["skill"])?;
    let groups = &session.skill_set()?.groups;
    let group = &groups[index];
    if group.source.is_some() {
        return Err(failed("this group is granted by an item and cannot take an imbued support"));
    }
    let slot = group.slot.clone().ok_or_else(|| failed("choose the item this group is socketed in first"))?;
    if session.imbued_of(group, groups)["editable"] != true {
        return Err(failed(format!("{slot} already has an imbued support; an item holds only one")));
    }
    let wanted = params["gemId"].as_str().filter(|id| !id.is_empty());
    let gem = match wanted {
        None => None,
        Some(id) => {
            let skills = session.engine.skills();
            let info = skills.gems_by_id.get(id).or_else(|| skills.gems_by_id.values().find(|info| info.is_support && info.name.eq_ignore_ascii_case(id)));
            let info = info.filter(|info| skills.effects.get(&info.granted_effect_id).is_some_and(|effect| effect.support));
            let info = info.ok_or_else(|| failed(format!("{id} cannot be an imbued support")))?;
            Some(Gem { name_spec: info.name.clone(), level: 1, count: 1, enabled: true, enable_global: [true; 2], imbued: true, ..Default::default() })
        }
    };
    session.skill_edit(|own| {
        let taken = |group: &SocketGroup| group.slot.as_ref() == Some(&slot) && group.source.is_none() && group.gems.iter().any(|gem| gem.imbued);
        for (at, group) in own.groups_mut()?.iter_mut().enumerate().filter(|(at, group)| *at == index || taken(group)) {
            group.gems.retain(|gem| !gem.imbued);
            if let Some(gem) = gem.clone().filter(|_| at == index || group.slot.is_some()) {
                group.gems.insert(0, gem);
            }
        }
        Ok(())
    })
}
