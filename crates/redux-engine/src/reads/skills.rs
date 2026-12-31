use std::collections::BTreeSet;

use redux_calc::group_skills::{GroupReader, GroupSkill};
use redux_core::{Build, Gem, Item, ItemSet, Result, SocketGroup};
use redux_data::gem_words::plain_name;
use redux_data::skills::GrantedEffectDef;
use redux_mods::{ModFlags, ModType};
use serde_json::{json, Value};

use super::gems::{is_generated, Socketed};
use super::jewels::{names_of, rarity_of};
use super::nodes::ShownTree;
use super::companions::CALL_MERCENARY;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("get_skills", get_skills)];

pub(super) const STRENGTH: &str = "^xE05030";
pub(super) const DEXTERITY: &str = "^x70FF70";
pub(super) const INTELLIGENCE: &str = "^x7070FF";

const NORMAL: &str = "^xC8C8C8";
const SCION: &str = "^xFFF0F0";
const ABYSSAL: &str = "^xB0B0B0";

const SHAPESHIFT_GEMS: [&str; 3] = ["Metadata/Items/Gems/SkillGemBearMaul", "Metadata/Items/Gem/SkillGemWolfShred", "Metadata/Items/Gems/SkillGemRend"];

/// The slots whose items hold gems in PoE1, with the labels of the Skills tab.
const SOCKET_SLOTS: [(&str, &str); 13] = [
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

const TWO_HANDED: [&str; 7] = ["Bow", "Staff", "Warstaff", "Two Handed Axe", "Two Handed Mace", "Two Handed Sword", "Fishing Rod"];

pub(super) fn color_code(color: u8) -> &'static str {
    match color {
        1 => STRENGTH,
        2 => DEXTERITY,
        3 => INTELLIGENCE,
        _ => NORMAL,
    }
}

fn socket_letter(color: u8) -> Option<char> {
    [None, Some('R'), Some('G'), Some('B'), Some('W')].get(color as usize).copied().flatten()
}

/// The weapon set a slot belongs to.
pub(super) fn weapon_set_of(slot: &str) -> Option<u32> {
    let worn = slot.starts_with("Weapon 1") || slot.starts_with("Weapon 2");
    worn.then(|| if slot.contains("Swap") { 2 } else if slot.contains("Set 3") { 3 } else { 1 })
}

/// The name PoB's calculation has for a slot: the weapons in use go by their first set.
pub(super) fn used_slot(slot: &str) -> &str {
    slot.strip_suffix(" Swap").or_else(|| slot.strip_suffix(" Set 3")).filter(|_| slot.starts_with("Weapon ")).unwrap_or(slot)
}

/// The sockets of an item in order: the letter of each and whether a link joins it to the one before.
fn sockets_of(item: &Item) -> Vec<(char, bool)> {
    let mut linked = false;
    let mut out = Vec::new();
    for letter in item.sockets.chars() {
        match letter {
            '-' => linked = true,
            letter if letter.is_ascii_alphabetic() => {
                out.push((letter, linked));
                linked = false;
            }
            _ => {}
        }
    }
    out
}

/// A group with its gems, without the support that an item is imbued with.
pub(super) struct ShownGroup<'a> {
    pub index: usize,
    pub group: &'a SocketGroup,
    pub gems: Vec<(usize, &'a Gem, Socketed<'a>)>,
    pub skills: Vec<GroupSkill>,
}

pub(super) struct Groups<'a> {
    build: &'a Build,
    pub on: ShownTree<'a>,
    lines: Vec<String>,
    pub list: Vec<ShownGroup<'a>>,
    weapon_sets: u32,
    pub main: usize,
}

impl ShownGroup<'_> {
    /// The first skill that the gems of the group are.
    fn first_skill(&self) -> Option<&str> {
        let own = self.gems.iter().filter_map(|(_, _, gem)| gem.listed).find(|gem| !gem.is_support);
        own.map(|gem| gem.row.name.as_str())
    }

    pub(super) fn display_label(&self) -> String {
        if !self.group.label.trim().is_empty() {
            return self.group.label.clone();
        }
        let named = |(_, gem, own): &(usize, &Gem, Socketed)| {
            let effect = own.effect.filter(|effect| gem.enabled && !effect.support)?;
            let summons = effect.name.starts_with("Companion:") || effect.name.starts_with("Spectre:");
            Some(if summons { own.name.clone() } else { own.listed.filter(|_| !effect.name.starts_with("Vaal ")).map_or_else(|| plain_name(&effect.name), |gem| gem.row.name.clone()) })
        };
        let names: Vec<String> = self.gems.iter().filter_map(named).collect();
        if names.is_empty() { "<No active skills>".into() } else { names.join(", ") }
    }
}

/// Where the calculation numbers the passives of cluster jewels and the chosen effects of masteries from.
const OF_CLUSTER_NOTABLE: u32 = 200_000;
const OF_MASTERY: u32 = 250_000;

impl<'a> Read<'a> {
    pub(super) fn settled(&self) -> Build {
        let tree = self.engine.tree_for_build(self.build);
        redux_calc::gear_state::with_settled_weapon_sets(self.build, Some(tree), Some(self.engine.bases()), self.engine.skills())
    }

    fn group_reader<'b>(&'b self, build: &'b Build, lines: &'b [String]) -> GroupReader<'b> {
        GroupReader { build, lines, tree: Some(self.engine.tree_for_build(self.build)), bases: Some(self.engine.bases()), skills: self.engine.skills() }
    }

    pub(super) fn companion_problem(&self, build: &Build, set: Option<&ItemSet>, effect: &GrantedEffectDef, summon: &GroupSkill) -> Option<&'static str> {
        self.group_reader(build, &[]).companion_problem(set, effect, summon)
    }

    pub(super) fn shown_skills(&self, build: &Build, index: usize, group: &SocketGroup) -> Vec<GroupSkill> {
        if index != build.main_group_index() && !(group.enabled && self.is_slot_active(build, group)) {
            return Vec::new();
        }
        self.group_reader(build, &[]).skills_of(group)
    }

    /// The lines of the taken passives and of the worn items.
    fn lines_on<'b>(on: &'b ShownTree, build: &'b Build) -> impl Iterator<Item = String> + 'b {
        let taken: Vec<String> = on.taken.iter().filter_map(|&id| on.node(id)).flat_map(|node| node.lines).collect();
        let says = |line: &str, words: &str| line.to_ascii_lowercase().contains(words);
        let uses_bonded = taken.iter().any(|line| says(line, "gain the benefits of bonded modifiers"));
        let worn = build.equipped_items().into_iter().flat_map(move |(_, item)| {
            let counts_bonded = uses_bonded || item.all_mod_lines().any(|line| says(&line.text, "gain the benefits of their bonded modifiers"));
            item.all_mod_lines().filter(move |line| counts_bonded || !line.bonded).map(|line| line.text.clone())
        });
        taken.into_iter().chain(worn)
    }

    /// Those lines and the custom modifiers that are on.
    pub(super) fn active_lines(&self, build: &Build) -> Result<Vec<String>> {
        let on = self.shown_tree()?;
        let custom = build.active_config_set_ref().into_iter().flat_map(|set| &set.custom_mods).filter(|block| block.enabled);
        let custom = custom.flat_map(|block| block.text.lines()).map(|line| line.trim().to_string());
        Ok(Self::lines_on(&on, build).chain(custom).collect())
    }

    pub(super) fn groups<'b>(&'b self, build: &'b Build) -> Result<Groups<'b>> {
        let main = build.main_group_index();
        let on = self.shown_tree()?;
        let lines: Vec<String> = Self::lines_on(&on, build).map(|line| line.to_lowercase()).collect();
        let reader = self.group_reader(build, &lines);
        let own = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        let mut is_hired = false;
        let list = own.iter().enumerate().map(|(index, group)| {
            let mut gems = Vec::with_capacity(group.gems.len());
            for (place, gem) in group.gems.iter().enumerate().filter(|(_, gem)| !gem.imbued) {
                gems.push((place, gem, self.socketed(group, gems.len(), gem)?));
            }
            let used = index == main || group.enabled && self.is_slot_active(build, group);
            let mut skills = if used { reader.skills_of(group) } else { Vec::new() };
            skills.retain(|skill| skill.effect != CALL_MERCENARY || !std::mem::replace(&mut is_hired, true));
            Ok(ShownGroup { index, group, gems, skills })
        });
        let weapon_sets = self.weapon_set_count(&super::build_info::PointsUsed::default())?;
        let list = list.collect::<Result<_>>()?;
        Ok(Groups { build, on, lines, list, weapon_sets, main })
    }

    pub(super) fn is_slot_active(&self, build: &Build, group: &SocketGroup) -> bool {
        let active = build.active_item_set_ref().map_or(1, |set| set.weapon_set);
        self.is_poe2() || group.slot.as_deref().and_then(weapon_set_of).is_none_or(|set| set == active)
    }

    /// The item that lies in a slot, also in one that the character cannot use.
    pub(super) fn item_in(&self, slot: &str) -> Option<&Item> {
        self.build.items.get(self.build.active_item_set_ref()?.slots.get(slot)?)
    }

    fn pickup(&self, group: &SocketGroup, place: usize) -> Option<usize> {
        let own = group.gems.get(place)?.pickup.filter(|_| !is_generated(group, place))?;
        let groups = &self.build.active_skill_set_ref()?.groups;
        let chosen = groups.iter().flat_map(|group| group.gems.iter().enumerate().filter(|(place, _)| !is_generated(group, *place)));
        Some(1 + chosen.filter(|(_, gem)| gem.pickup.is_some_and(|other| other < own)).count())
    }

    fn gem_json(&self, shown: &ShownGroup, place: usize) -> Result<Value> {
        let (_, gem, own) = &shown.gems[place];
        let group = shown.group;
        let generated = is_generated(group, place);
        let skills = self.engine.skills();
        let effects: Vec<&GrantedEffectDef> = match own.listed {
            Some(listed) => listed.effects.iter().filter_map(|id| skills.effects.get(id)).collect(),
            None => own.effect.into_iter().collect(),
        };
        let is_on = |place: usize| gem.enable_global.get(place).copied().unwrap_or(false);
        let gives_skill = effects.iter().enumerate().any(|(place, effect)| !effect.support && (!effect.has_global_effect() || is_on(place)));
        let from_source = own.effect.is_some_and(|effect| effect.from_item || effect.from_tree) || generated && group.source.as_deref().is_some_and(|own| own != "Explode");
        let global: Vec<Value> = effects
            .iter()
            .take(2)
            .zip(1..)
            .filter(|(effect, _)| !effect.support)
            .map(|(effect, index)| json!({ "index": index, "name": plain_name(&effect.name), "enabled": is_on(index - 1) }))
            .collect();
        let is_vaal = !self.is_poe2() && own.listed.is_some_and(|gem| gem.row.is_vaal);
        Ok(json!({
            "index": place + 1,
            "pickup": self.pickup(group, place),
            "nameSpec": own.name,
            "name": own.listed.map(|gem| gem.row.name.clone()).or(Some(own.name.clone()).filter(|name| !name.is_empty())).or(own.effect.map(|effect| plain_name(&effect.name))),
            "gemId": own.listed.filter(|_| !generated).map(|gem| gem.id.as_str()),
            "skillId": own.effect.map(|effect| effect.id.as_str()),
            "level": gem.level,
            "levelCap": if place == 0 { self.level_cap(group, gem, own)? } else { Value::Null },
            "maxLevel": own.listed.map_or(20, |gem| gem.max_level),
            "quality": gem.quality,
            "enabled": gem.enabled,
            "support": own.listed.is_some_and(|gem| gem.is_support),
            "color": own.effect.map_or("^8", |effect| color_code(effect.color)),
            "socketColour": own.listed.and_then(|gem| socket_letter(gem.color)),
            "count": (own.listed.is_some() || !own.name.is_empty()).then_some(gem.count),
            "countable": gives_skill && !(self.is_poe2() && generated),
            "globalEffects": (is_vaal && !global.is_empty()).then_some(global),
            "corrupted": gem.corrupted,
            "corruptLevel": gem.corrupt_level,
            "corruptible": self.is_poe2() && gives_skill && !from_source,
            "errMsg": own.error,
            "granted": own.listed.and_then(|gem| gem.granted_note()),
        }))
    }

    /// The level an item grants when the character cannot use all of it, and what is missing.
    fn level_cap(&self, group: &SocketGroup, gem: &Gem, own: &Socketed) -> Result<Value> {
        let from_item = self.is_poe2() && group.source.as_deref().is_some_and(|source| source.starts_with("Item:"));
        let Some(listed) = own.listed.filter(|_| from_item) else { return Ok(Value::Null) };
        let Some(grants) = redux_calc::group_skills::level_from_item(self.build, group, &listed.row.name).filter(|&grants| gem.level < grants) else {
            return Ok(Value::Null);
        };
        let level = listed.level_requirement(self, grants).unwrap_or(0);
        let mut needs = Vec::new();
        if level > self.build.level {
            needs.push(json!({ "stat": "level", "need": level, "have": self.build.level }));
        }
        let outputs = self.engine.outputs()?;
        for (name, need) in ["Str", "Dex", "Int"].into_iter().zip(listed.needed_attributes(self, grants)) {
            let have = (outputs.player.get(name).unwrap_or(0.0) + 0.5).floor().max(0.0);
            if need > have {
                needs.push(json!({ "stat": name, "need": need, "have": have }));
            }
        }
        Ok(json!({ "grants": grants, "needs": needs }))
    }

    pub(super) fn granted_by(&self, groups: &Groups, group: &SocketGroup) -> Result<Value> {
        let build = groups.build;
        let Some(source) = group.source.as_deref() else { return Ok(Value::Null) };
        let from = |kind: &str, item: Option<String>, node: Option<String>, sources: Value| {
            json!({ "kind": kind, "item": item, "node": node, "slot": group.slot, "source": source, "sources": sources })
        };
        if source == "Default Attack" {
            let weapon = group.slot.as_deref().and_then(|slot| self.item_in(slot));
            let name = weapon.map(names_of).map(|(name, title)| title.map_or(name, str::to_string));
            return Ok(from("attack", name, None, Value::Null));
        }
        let item = source.strip_prefix("Item:").and_then(|own| own.split_once(':'));
        if let Some((id, name)) = item {
            let own = id.parse().ok().and_then(|id: u32| build.items.get(&id)).map(|item| names_of(item).0);
            return Ok(from("item", own.or_else(|| Some(name.to_string())), None, Value::Null));
        }
        let node = source.strip_prefix("Tree:").and_then(|id| id.parse().ok()).and_then(|id| groups.on.node(id).map(|node| node.name));
        Ok(match node {
            Some(name) => from("node", None, Some(name), Value::Null),
            None => from("mechanic", None, None, self.mechanic_sources(groups, source)?),
        })
    }

    /// The items and passives that make enemies explode or that give Thorns damage.
    fn mechanic_sources(&self, groups: &Groups, mechanic: &str) -> Result<Value> {
        let parser = self.engine.parser();
        let explodes = mechanic == "Explode";
        let stats: Vec<_> = if explodes {
            parser.stats.explode.to_vec()
        } else {
            let kinds = ["Physical", "Fire", "Cold", "Lightning", "Chaos"];
            kinds.iter().flat_map(|kind| ["Min", "Max"].map(|end| format!("{kind}{end}"))).flat_map(|name| parser.resolve_pob_stat(&name, None).to_vec()).collect()
        };
        let ids: BTreeSet<u32> = self.engine.with_base(|base| {
            let own = stats.iter().flat_map(|&stat| base.mod_db.slice(stat)).filter(|m| m.ty == ModType::Base);
            own.filter(|m| explodes || m.flags.contains(ModFlags::THORNS)).map(|m| m.source_id).collect()
        })?;
        let of_skill = |name: Option<String>| name.map(|name| json!({ "name": name, "kind": "skill", "rarity": null }));
        let book = self.gem_book()?;
        let gives_thorns = |gem: &redux_core::Gem| book.skills.get(&gem.skill_id).is_some_and(|words| words.grants_thorns);
        let mut found: Vec<Value> = Vec::new();
        for id in ids {
            let named = |id: u32| groups.on.words.nodes.get(&id).map(|node| node.name.clone());
            let of_passive = |name: Option<String>| name.map(|name| json!({ "name": name, "kind": "node", "rarity": null }));
            let row = match id {
                1..100_000 => of_passive(groups.on.node(id).map(|node| node.name)),
                OF_CLUSTER_NOTABLE..OF_MASTERY => of_passive(named(id - OF_CLUSTER_NOTABLE)),
                OF_MASTERY..300_000 => of_passive(named(id - OF_MASTERY).or_else(|| named(id - OF_CLUSTER_NOTABLE))),
                100_000..200_000 => groups.build.items.get(&(id % 50_000)).map(|item| {
                    let (name, title) = names_of(item);
                    json!({ "name": title.map_or(name, str::to_string), "kind": "item", "rarity": rarity_of(item) })
                }),
                300_000..350_000 => {
                    let (group, gem) = ((id - 300_000) / 100, (id - 300_000) % 100);
                    let group = groups.build.active_skill_set_ref().and_then(|set| set.groups.get(group as usize));
                    let own = group.and_then(|group| group.gems.get(gem as usize));
                    let giver = group.filter(|_| !explodes).and_then(|group| group.gems.iter().filter(|gem| gem.enabled).find(|gem| gives_thorns(gem)));
                    let effects = &self.engine.skills().effects;
                    let granted = giver.and_then(|gem| self.engine.skills().granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &gem.skill_id).find(|effect| !effect.support));
                    of_skill(granted.or_else(|| effects.get(&own?.skill_id)).map(|effect| effect.name.clone()))
                }
                _ => None,
            };
            found.extend(row.filter(|row| !found.iter().any(|known| known["name"] == row["name"])));
        }
        if !explodes {
            let gems = groups.list.iter().filter(|shown| shown.group.enabled).flat_map(|shown| &shown.group.gems);
            for gem in gems.filter(|gem| gem.enabled && gives_thorns(gem)) {
                let row = of_skill(self.engine.skills().effects.get(&gem.skill_id).map(|effect| effect.name.clone()));
                found.extend(row.filter(|row| !found.iter().any(|known| known["name"] == row["name"])));
            }
        }
        found.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(found.into())
    }

    fn weapon_sets(&self, groups: &Groups, shown: &ShownGroup) -> Value {
        let group = shown.group;
        if !self.is_poe2() || group.mercenary {
            return Value::Null;
        }
        let granted = group.source.as_deref().is_some_and(|source| source == "Default Attack" || source.starts_with("Item:"));
        let locked = granted && group.slot.as_deref().and_then(weapon_set_of).is_some();
        let mut on: Vec<bool> = group.excluded_weapon_sets.iter().map(|out| !out).take(groups.weapon_sets as usize).collect();
        let reader = self.group_reader(groups.build, &groups.lines);
        let everywhere = !locked && reader.keeps_every_set(group, &shown.skills);
        let usable = if locked { on.clone() } else { reader.usable_sets(group, shown.skills.get(group.main_active_skill.max(1) as usize - 1), groups.weapon_sets) };
        if everywhere {
            on.fill(true);
        } else if !locked {
            let any_usable = usable.contains(&true);
            let any_on = on.iter().zip(&usable).any(|(on, usable)| *on && *usable);
            for (on, usable) in on.iter_mut().zip(&usable) {
                *on = !any_usable || *usable && (*on || !any_on);
            }
        }
        let sets: Vec<Value> = on.iter().zip(&usable).zip(1..).map(|((on, usable), set)| json!({ "set": set, "on": on, "usable": usable })).collect();
        json!({ "sets": sets, "lock": if locked { json!("item") } else if everywhere { json!("spirit") } else { Value::Null } })
    }

    fn attack_forms(&self, shown: &ShownGroup) -> Result<Value> {
        let own = shown.gems.first().and_then(|(_, _, gem)| gem.effect).filter(|_| self.is_poe2() && shown.group.source.as_deref() == Some("Default Attack"));
        let Some(own) = own else { return Ok(Value::Null) };
        let book = self.gem_book()?;
        let forms: Vec<_> = SHAPESHIFT_GEMS.iter().filter_map(|id| book.of_game_id(id)).collect();
        if !forms.iter().any(|gem| gem.row.effect == own.id) {
            return Ok(Value::Null);
        }
        Ok(forms.iter().map(|gem| json!({ "skillId": gem.row.effect, "name": gem.row.name, "on": gem.row.effect == own.id })).collect())
    }

    fn imbued(&self, groups: &Groups, group: &SocketGroup) -> Result<Value> {
        if self.is_poe2() || group.source.is_some() {
            return Ok(Value::Null);
        }
        let book = self.gem_book()?;
        let name_in = |group: &SocketGroup| group.gems.iter().find(|gem| gem.imbued).map(|gem| gem.name_spec.clone());
        let name = name_in(group);
        let gem = name.as_deref().and_then(|name| book.imbued(name));
        let owned = groups.list.iter().any(|other| other.group.slot == group.slot && name_in(other.group).is_some_and(|name| book.imbued(&name).is_some()));
        Ok(json!({
            "name": gem.map(|gem| gem.row.name.clone()).or_else(|| name.clone()),
            "gemId": gem.map(|gem| &gem.id),
            "color": gem.map(|gem| color_code(gem.color)),
            "editable": group.slot.is_some() && (!owned || name.is_some()),
        }))
    }

    fn item_sockets(&self, groups: &Groups, group: &SocketGroup) -> Value {
        let slot = group.slot.as_deref().filter(|_| !self.is_poe2() && group.source.is_none());
        let Some((slot, item)) = slot.and_then(|slot| Some((slot, self.item_in(slot)?))) else { return Value::Null };
        let Some(base) = self.engine.bases().for_item(item) else { return Value::Null };
        let limit = match base.item_class.as_str() {
            "Body Armour" => 6,
            class if TWO_HANDED.contains(&class) => 6,
            "Helmet" | "Gloves" | "Boots" => 4,
            "Shield" => 3,
            _ if base.attack_rate.is_some() => 3,
            _ => return json!({ "text": null, "socketable": false, "canOptimise": false }),
        };
        let sockets = sockets_of(item);
        let fits_all = |line: &str| ["ignoring socket colour", "always have the quality bonus from socket colour"].iter().any(|words| line.contains(words));
        let always_fits = item.all_mod_lines().any(|line| fits_all(&line.text.to_lowercase()));
        let mut free = limit - sockets.iter().filter(|(letter, _)| *letter == 'A').count() as i64;
        let (mut offset, mut can_optimise) = (0, false);
        for other in groups.list.iter().filter(|other| other.group.slot.as_deref() == Some(slot)) {
            for (place, (_, _, gem)) in other.gems.iter().enumerate() {
                let Some(effect) = gem.effect.filter(|_| free > 0) else { continue };
                let letter = socket_letter(effect.color).filter(|letter| *letter != 'W');
                let fits = always_fits || letter.is_some() && sockets.get(offset + place).map(|(own, _)| *own) == letter;
                can_optimise |= !fits;
                free -= 1;
            }
            offset += other.gems.len();
        }
        let mut text = String::new();
        for (place, (letter, linked)) in sockets.iter().enumerate() {
            if place > 0 {
                text.push_str(if *linked { "^7=" } else { "  " });
            }
            text.push_str(match letter {
                'R' => STRENGTH,
                'G' => DEXTERITY,
                'B' => INTELLIGENCE,
                'W' => SCION,
                _ => ABYSSAL,
            });
            text.push(*letter);
        }
        json!({ "text": text, "socketable": true, "canOptimise": can_optimise })
    }

    pub(super) fn skill_name(&self, skill: &GroupSkill) -> String {
        let Some(effect) = self.engine.skills().effects.get(&skill.effect) else { return "?".into() };
        let minion = skill.minion.as_ref().and_then(|kind| self.engine.skills().minions.get(kind));
        let name = plain_name(&effect.name);
        if let (true, Some(minion)) = (self.is_poe2(), minion) {
            for kind in ["Companion:", "Spectre:"] {
                if name.starts_with(kind) {
                    return format!("{kind} {}", minion.name);
                }
            }
        }
        let context = effect.name.split_once("<<support_context_").and_then(|(_, rest)| rest.split_once(">>")).map(|(context, _)| context);
        let name = match context {
            Some("attack") => format!("{} (Attack)", name.trim_end_matches("()").trim_end()),
            Some("spell") => format!("{} (Spell)", name.trim_end_matches("()").trim_end()),
            _ => name,
        };
        let without = name.split_once("{0}").map(|(before, after)| format!("{}{after}", before.trim_end().trim_end_matches(':').trim_end()));
        without.unwrap_or(name).trim().to_string()
    }

    fn skills_json(&self, groups: &Groups, shown: &ShownGroup) -> Result<Vec<Value>> {
        let chosen = shown.group.main_active_skill.max(1) as usize - 1;
        let chosen = if shown.index == groups.main { chosen.min(shown.skills.len().saturating_sub(1)) } else { chosen };
        let rows = shown.skills.iter().enumerate().map(|(place, skill)| {
            let mut row = json!({ "index": place + 1, "name": self.skill_name(skill) });
            if place == chosen {
                self.add_choices(groups, shown, skill, &mut row)?;
            }
            Ok(row)
        });
        rows.collect()
    }

    fn add_choices(&self, groups: &Groups, shown: &ShownGroup, skill: &GroupSkill, row: &mut Value) -> Result<()> {
        let (Some(effect), Some(gem)) = (self.engine.skills().effects.get(&skill.effect), shown.group.gems.get(skill.gem)) else { return Ok(()) };
        let book = self.gem_book()?;
        let mut words = book.skills.get(&skill.effect).cloned().unwrap_or_default();
        if let Some(base) = effect.base_skill.as_ref().and_then(|own| book.skills.get(own)).filter(|_| words.parts.is_empty()) {
            words.parts = base.parts.clone();
        }
        let part = gem.skill_part.unwrap_or(1);
        if words.parts.len() > 1 {
            row["parts"] = words.parts.iter().map(|part| json!({ "name": part.name, "stages": part.stages })).collect();
            row["part"] = part.into();
        }
        if words.stat_sets.len() > 1 {
            row["statSets"] = json!(words.stat_sets);
            let picked = gem.stat_sets.iter().find(|(own, _)| *own == skill.effect).map(|(_, index)| *index);
            row["statSet"] = picked.unwrap_or_else(|| effect.default_stat_set()).into();
        }
        let part_stages = words.parts.len() > 1 && words.parts.get(part as usize - 1).is_some_and(|part| part.stages);
        if skill.has_stages && !skill.is_disabled || part_stages {
            row["hasStages"] = true.into();
            row["stageCount"] = gem.skill_stage_count.unwrap_or(1).into();
        }
        if skill.is_disabled {
            return Ok(());
        }
        if skill.uses_mines {
            row["hasMines"] = true.into();
            row["mineCount"] = gem.skill_mine_count.into();
        }
        let minions = &self.engine.skills().minions;
        if effect.minion_has_item_set {
            let sets = &groups.build.item_sets;
            let hired = gem.skill_id == CALL_MERCENARY;
            let used = if hired { super::loadouts::character_item_sets(self.build) } else { Vec::new() };
            let own = gem.skill_minion_item_set.filter(|id| sets.iter().any(|set| set.id == *id)).or(sets.first().map(|set| set.id));
            let offered = sets.iter().filter(|set| Some(set.id) == own && hired || !used.contains(&set.id));
            row["minionItemSets"] = offered.map(|set| json!({ "id": set.id, "title": if set.title.is_empty() { "Default" } else { &set.title } })).collect();
            row["minionItemSet"] = gem.skill_minion_item_set.or(sets.first().map(|set| set.id)).into();
        } else if !skill.minions.is_empty() {
            row["minions"] = skill.minions.iter().filter_map(|id| minions.get(id)).map(|own| json!({ "id": own.id, "name": own.name })).collect();
            row["minion"] = json!(skill.minion);
        }
        let library = match effect.name.as_str() {
            _ if !effect.minion_list.is_empty() => None,
            _ if !self.is_poe2() => effect.id.starts_with("RaiseSpectre").then_some("spectre"),
            name if name.starts_with("Spectre:") => Some("spectre"),
            name if name.starts_with("Companion:") => Some("beast"),
            _ => None,
        };
        if let Some(library) = library {
            row["minionLibrary"] = library.into();
        }
        if !skill.minion_skills.is_empty() {
            let names = skill.minion_skills.iter().filter_map(|id| self.engine.skills().effects.get(id)).map(|own| plain_name(&own.name));
            row["minionSkills"] = names.collect();
            row["minionSkill"] = gem.skill_minion_skill.unwrap_or(1).clamp(1, skill.minion_skills.len() as u32).into();
        }
        if self.is_poe2() && shown.index == groups.main {
            let sources = self.engine.base_of(groups.build).skill.trigger_sources;
            if !sources.is_empty() {
                let name = |id: &String| self.engine.skills().effects.get(id).map(|own| plain_name(&own.name));
                row["triggerSources"] = sources.iter().map(|id| json!({ "id": id, "name": name(id) })).collect();
                row["triggerSource"] = json!(shown.group.unread.attrs.iter().find(|(name, _)| name == "triggerSource").map(|(_, id)| id));
            }
        }
        Ok(())
    }

    fn socket_slots(&self) -> Value {
        if self.is_poe2() {
            return Value::Null;
        }
        let row = |(slot, label): &(&str, &str)| json!({ "slot": slot, "label": label, "item": self.item_in(slot).map(|item| names_of(item).0) });
        SOCKET_SLOTS.iter().map(row).collect()
    }

    fn main_of_each_weapon_set(&self, groups: &Groups) -> Value {
        let Some(worn) = groups.build.active_item_set_ref() else { return Value::Null };
        let wears_more = worn.slots.iter().any(|(slot, id)| *id != 0 && weapon_set_of(slot).is_some_and(|set| set > 1));
        if groups.weapon_sets < 3 && !wears_more {
            return Value::Null;
        }
        let slot_set = |group: &SocketGroup| group.slot.as_deref().and_then(weapon_set_of);
        let usable = |group: &SocketGroup, set: u32| {
            slot_set(group).is_none_or(|own| own == set) && !(self.is_poe2() && group.excluded_weapon_sets.get(set as usize - 1) == Some(&true))
        };
        let marks = self.remembered_mains();
        let main = groups.list.get(groups.main).map(|own| own.group);
        let main_for = |set: u32| {
            let marked = groups.list.iter().find(|own| marks.contains(&(own.index as u32 + 1, set)) && own.group.enabled && usable(own.group, set));
            marked.map(|own| own.index + 1).or_else(|| {
                let main = main?;
                if usable(main, set) {
                    return Some(groups.main + 1);
                }
                slot_set(main)?;
                groups.list.iter().find(|own| slot_set(own.group) == Some(set)).map(|own| own.index + 1)
            })
        };
        let sets: Vec<Value> = (1..=groups.weapon_sets)
            .map(|set| {
                let current = (set == worn.weapon_set && main.is_some_and(|main| usable(main, set))).then_some(groups.main + 1);
                json!({ "set": set, "group": current.or_else(|| main_for(set)) })
            })
            .collect();
        json!({ "active": worn.weapon_set, "sets": sets })
    }

    /// The group and weapon set of each main skill the user chose per set, which Redux adds to the file.
    fn remembered_mains(&self) -> Vec<(u32, u32)> {
        let xml = self.build.unread.get("").into_iter().flat_map(|own| &own.xml).filter(|xml| xml.contains("<WeaponSetSkills"));
        let number = |entry: &str, name: &str| entry.split_once(&format!(" {name}=\""))?.1.split('"').next()?.parse::<u32>().ok();
        let marks = xml.flat_map(|xml| xml.split("<Main").skip(1));
        marks.filter(|entry| number(entry, "skillSet") == Some(self.build.active_skill_set)).filter_map(|entry| Some((number(entry, "group")?, number(entry, "set")?))).collect()
    }
}

/// True for a granted group that only hires the mercenary, which PoB never offers as a main skill.
fn calls_mercenary(shown: &ShownGroup) -> bool {
    shown.group.source.is_some() && shown.gems.first().is_some_and(|(_, gem, _)| gem.skill_id == CALL_MERCENARY)
}

fn get_skills(read: &Read) -> Result<Value> {
    let build = read.settled();
    let groups = read.groups(&build)?;
    let mut rows = Vec::with_capacity(groups.list.len());
    for shown in &groups.list {
        let group = shown.group;
        let gems = (0..shown.gems.len()).map(|place| read.gem_json(shown, place)).collect::<Result<Vec<_>>>()?;
        let main_skill = group.main_active_skill as usize;
        rows.push(json!({
            "index": shown.index + 1,
            "label": group.label,
            "displayLabel": shown.display_label(),
            "enabled": group.enabled,
            "includeInFullDPS": group.include_in_full_dps,
            "slot": group.slot,
            "slotEnabled": read.is_slot_active(&build, group),
            "itemSockets": read.item_sockets(&groups, group),
            "imbued": read.imbued(&groups, group)?,
            "source": group.source,
            "groupCount": group.source.as_ref().map(|_| group.group_count.unwrap_or(1).max(1)),
            "grantedBy": read.granted_by(&groups, group)?,
            "mercenary": group.mercenary,
            "weaponSets": read.weapon_sets(&groups, shown),
            "attackForms": read.attack_forms(shown)?,
            "mainActiveSkill": if calls_mercenary(shown) { json!(null) } else if shown.index == groups.main && !shown.skills.is_empty() { main_skill.min(shown.skills.len()).into() } else { main_skill.into() },
            "gems": gems,
            "skills": read.skills_json(&groups, shown)?,
            "isMainSkill": shown.index == groups.main,
        }));
    }
    for (index, shown) in groups.list.iter().enumerate() {
        let from_item = shown.group.source.as_deref().is_some_and(|source| source.starts_with("Item:"));
        let Some(name) = shown.first_skill().filter(|_| from_item) else { continue };
        let copy = groups.list.iter().position(|other| other.index != index && other.group.source.is_none() && other.first_skill() == Some(name));
        if let Some(copy) = copy {
            rows[index]["duplicateOf"] = (copy + 1).into();
            rows[copy]["grantedCopy"] = (index + 1).into();
        }
    }
    let mut sets = super::sets::list_skill_sets(read)?;
    Ok(json!({
        "socketGroups": rows,
        "mainSocketGroup": groups.main + 1,
        "skillSets": sets["skillSets"].take(),
        "activeSkillSet": sets["activeSkillSet"].take(),
        "socketSlots": read.socket_slots(),
        "weaponSetMains": read.main_of_each_weapon_set(&groups),
    }))
}
