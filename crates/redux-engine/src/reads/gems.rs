use std::collections::BTreeMap;

use redux_core::{Game, Gem, Result, SocketGroup};
use redux_data::gem_words::{plain_name, GemRow, GemWords, SkillRow};
use redux_data::skills::{GemInfo, GrantedEffectDef, SkillDatabase};

use super::{Read, Words};

const GEM_TIER_LEVELS: [u32; 20] = [1, 3, 6, 10, 14, 18, 22, 26, 31, 36, 41, 46, 52, 58, 64, 66, 72, 78, 84, 90];
const SUPPORT_TIER_LEVELS: [u32; 5] = [1, 16, 33, 45, 55];
const LINEAGE_LEVEL: u32 = 65;

/// Supports that patch 1.0 removes, which the game's tables still hold.
const REMOVED_SUPPORTS: [&str; 4] = ["SupportAlignmentPlayer", "SupportAlignmentPlayerTwo", "Brutus' Brain", "Catha's Brilliance"];
/// Kalguuran supports have no tier because gemcutting does not make them.
const UNTIERED_SUPPORTS: [&str; 7] =
    ["Concussive Runes", "Fist Of Kalguur", "Healing Runes", "Runeforged Blades", "Runic Extraction", "Runic Infusion", "Scouring Flame"];

/// A gem as the lists show it.
#[derive(Clone, Debug, Default)]
pub(crate) struct ListedGem {
    pub id: String,
    pub row: GemRow,
    /// Every skill of the gem in the order it is shown.
    pub effects: Vec<String>,
    pub max_level: u32,
    pub is_support: bool,
    pub is_mercenary: bool,
    pub is_legacy: bool,
    pub color: u8,
}

/// Every gem of the game, with what the lists show about it.
#[derive(Debug, Default)]
pub(crate) struct GemBook {
    pub gems: BTreeMap<String, ListedGem>,
    pub skills: BTreeMap<String, SkillRow>,
    by_effect: BTreeMap<String, String>,
    by_name: BTreeMap<String, String>,
}

fn natural_max_level(row: &GemRow, effect: &GrantedEffectDef) -> u32 {
    let levels = effect.levels.len() as u32;
    row.max_level.unwrap_or_else(|| match levels {
        21.. => levels - 20,
        _ if effect.levels.get(&3).is_some_and(|level| !level.values.is_empty()) => 3,
        _ => 1,
    })
}

impl GemBook {
    pub fn new(words: GemWords, skills: &SkillDatabase, game: Game) -> Self {
        let mut book = Self { skills: words.skills, ..Self::default() };
        for (id, mut row) in words.gems {
            match row.name.as_str() {
                "Companion: {0}" => row.name = "Tamed Companion".into(),
                "Spectre: {0}" => row.name = "Summon Spectre".into(),
                _ => {}
            }
            let shown = skills.gems_by_id.get(&id).map(GemInfo::displayed_effect_ids).unwrap_or_default();
            let mut effects: Vec<String> = shown.into_iter().filter(|id| skills.effects.contains_key(*id)).cloned().collect();
            let barbs = match row.name.as_str() {
                "Barbs I" => Some("TriggeredBarbsPlayer"),
                "Barbs II" => Some("TriggeredBarbsPlayerTwo"),
                "Barbs III" => Some("TriggeredBarbsPlayerThree"),
                _ => None,
            };
            effects.extend(barbs.map(str::to_string).filter(|own| !effects.contains(own)));
            for alternate in ["AltX", "AltY"].iter().filter(|_| game == Game::Poe1 && row.is_vaal) {
                let Some(second) = row.second_effect.as_ref().map(|own| format!("{own}{alternate}")).filter(|own| skills.effects.contains_key(own)) else { continue };
                let base = book.skills.get(&second).and_then(|own| own.base_name.clone()).unwrap_or_default();
                let own = GemRow {
                    name: format!("Vaal {base}"),
                    base_name: None,
                    variant: row.variant.as_ref().map(|own| format!("{own}{alternate}")),
                    second_effect: Some(second.clone()),
                    max_level: row.max_level,
                    ..row.clone()
                };
                book.add(format!("{id}{alternate}"), own, vec![row.effect.clone(), second], skills, game);
            }
            book.add(id, row, effects, skills, game);
        }
        for (id, gem) in skills.gems_by_id.iter().filter(|(id, _)| id.starts_with("Mercenary/")) {
            let levels = skills.effects.get(&gem.granted_effect_id).map(|own| own.levels.len() as u32);
            let row = GemRow {
                name: plain_name(&gem.name),
                tag_text: Some("Mercenary".into()),
                game_id: "Mercenary".into(),
                variant: gem.variant_id.clone(),
                effect: gem.granted_effect_id.clone(),
                max_level: levels,
                tags: gem.tags.iter().cloned().collect(),
                ..GemRow::default()
            };
            book.add(id.clone(), row, vec![gem.granted_effect_id.clone()], skills, game);
        }
        book
    }

    fn add(&mut self, id: String, row: GemRow, effects: Vec<String>, skills: &SkillDatabase, game: Game) {
        let Some(effect) = skills.effects.get(&row.effect) else { return };
        let own = self.skills.get(&row.effect).cloned().unwrap_or_default();
        let left = |name: &str| REMOVED_SUPPORTS.contains(&name);
        let untiered = row.tier == Some(0) && !own.is_lineage && !UNTIERED_SUPPORTS.contains(&row.name.as_str());
        let gem = ListedGem {
            max_level: natural_max_level(&row, effect),
            is_support: effect.support,
            is_mercenary: row.game_id == "Mercenary",
            is_legacy: own.is_legacy || game == Game::Poe2 && effect.support && (untiered || left(&row.effect) || left(&row.name)),
            color: effect.color,
            effects,
            id: id.clone(),
            row,
        };
        let suffix = if gem.is_support && gem.row.effect != "SupportBarrage" { " support" } else { "" };
        let unique_trigger = game == Game::Poe2 && effect.from_item && effect.has_skill_type("InbuiltTrigger");
        if !gem.is_mercenary && !unique_trigger {
            self.by_name.insert(format!("{}{suffix}", gem.row.name.to_lowercase()), id.clone());
            if let Some(base) = &gem.row.base_name {
                self.by_name.entry(base.to_lowercase()).or_insert_with(|| id.clone());
            }
        }
        self.by_effect.insert(gem.row.effect.clone(), id.clone());
        self.gems.insert(id, gem);
    }

    pub fn of_effect(&self, effect: &str) -> Option<&ListedGem> {
        self.gems.get(self.by_effect.get(effect)?)
    }

    /// The gem the website calls so. A support has " Support" behind its name.
    pub fn called(&self, name: &str) -> Option<&ListedGem> {
        self.gems.get(self.by_name.get(&name.to_lowercase())?)
    }

    pub fn imbued(&self, name: &str) -> Option<&ListedGem> {
        let name = name.to_lowercase();
        let id = self.by_name.get(&format!("{name} support")).or_else(|| self.by_name.get(&name))?;
        self.gems.get(id).filter(|gem| gem.is_support)
    }

    pub fn of_game_id(&self, game_id: &str) -> Option<&ListedGem> {
        self.gems.values().find(|gem| gem.row.game_id == game_id)
    }

    fn named(&self, name: &str) -> Option<&ListedGem> {
        self.gems.values().find(|gem| !gem.is_mercenary && gem.row.name.eq_ignore_ascii_case(name))
    }
}

impl ListedGem {
    /// The character level the gem needs.
    pub fn needed_level(&self, read: &Read) -> Option<u32> {
        if !read.is_poe2() {
            return self.level_requirement(read, 1);
        }
        let tier = self.row.tier.filter(|tier| *tier > 0).map(|tier| tier as usize - 1);
        if self.is_support {
            return match tier {
                Some(tier) if !self.is_lineage(read) => SUPPORT_TIER_LEVELS.get(tier).copied(),
                _ => Some(LINEAGE_LEVEL),
            };
        }
        GEM_TIER_LEVELS.get(tier?).copied()
    }

    pub fn level_requirement(&self, read: &Read, level: u32) -> Option<u32> {
        read.engine.skills().effects.get(&self.row.effect)?.levels.get(&level).map(|own| own.level_requirement)
    }

    pub fn is_lineage(&self, read: &Read) -> bool {
        read.is_poe2() && (self.row.tags.iter().any(|tag| tag == "lineage") || read.gem_book().is_ok_and(|book| book.skills.get(&self.row.effect).is_some_and(|own| own.is_lineage)))
    }

    /// What the gem asks for at a level: Strength, Dexterity and Intelligence.
    pub fn needed_attributes(&self, read: &Read, level: u32) -> [f64; 3] {
        let level = f64::from(self.level_requirement(read, level).unwrap_or(0));
        self.row.shares.map(|share| {
            if share == 0.0 || read.is_poe2() && self.is_support {
                return 0.0;
            }
            let weight = (share / 100.0).powf(0.9);
            let (needed, least) = if read.is_poe2() {
                (((5.0 + (level - 3.0) * 1.7) * weight + 0.5).floor() + 4.0, 8.0)
            } else {
                (((20.0 + (level - 3.0) * 3.0) * weight * if self.is_support { 0.5 } else { 0.7 } + 0.5).floor(), 14.0)
            };
            if needed < least { 0.0 } else { needed }
        })
    }

    /// What gives a skill that no gem in a socket does.
    pub fn granted_note(&self) -> Option<String> {
        if self.row.tier != Some(0) || self.is_support {
            return None;
        }
        let variant = self.row.variant.as_deref().unwrap_or_default();
        Some(match &self.row.weapons {
            _ if variant == "PlayerDefaultUnarmed" => "default attack with empty hands, not a gem".into(),
            weapons if variant.starts_with("PlayerDefault") => {
                format!("default attack of {}; comes with the weapon, not a gem", weapons.as_deref().unwrap_or("the weapon"))
            }
            Some(weapons) => format!("comes with {weapons}, not a gem"),
            None => "granted by an item or effect, not a gem".into(),
        })
    }

    pub fn uncut(&self) -> Option<String> {
        let tier = self.row.tier.filter(|tier| *tier >= 1)?;
        let kind = if self.is_support { "Support" } else if tier % 2 == 0 { "Spirit" } else { "Skill" };
        Some(format!("Uncut {kind} Gem (Level {tier})"))
    }
}

/// A gem in a socket, or a skill that something grants, with the gem it is.
pub(super) struct Socketed<'a> {
    pub listed: Option<&'a ListedGem>,
    pub effect: Option<&'a GrantedEffectDef>,
    pub name: String,
    pub error: Option<String>,
}

pub(super) fn is_generated(group: &SocketGroup, place: usize) -> bool {
    place == 0 && group.source.is_some()
}

impl<'a> Read<'a> {
    pub(super) fn gem_book(&self) -> Result<&'a GemBook> {
        self.engine.words().gem_book(self.engine.skills(), self.game())
    }

    pub(super) fn socketed(&self, group: &SocketGroup, place: usize, gem: &Gem) -> Result<Socketed<'a>> {
        let book = self.gem_book()?;
        let skills = self.engine.skills();
        let of_gem = |listed: &'a ListedGem| Socketed {
            effect: skills.effects.get(&listed.row.effect),
            name: if gem.name_spec.starts_with("Companion:") || gem.name_spec.starts_with("Spectre:") { gem.name_spec.clone() } else { listed.row.name.clone() },
            listed: Some(listed),
            error: None,
        };
        let variants = || book.gems.values().filter(|own| !gem.gem_id.is_empty() && own.row.game_id == gem.gem_id);
        let variant = variants().find(|own| gem.variant_id.is_some() && own.row.variant == gem.variant_id);
        let first = || variants().find(|own| own.row.effect == gem.skill_id).or_else(|| variants().next().filter(|_| self.is_poe2()));
        if let Some(listed) = variant.or_else(first) {
            return Ok(of_gem(listed));
        }
        if gem.gem_id.is_empty() && !gem.skill_id.is_empty() {
            let granted = is_generated(group, place) && !self.is_poe2();
            if let Some(listed) = book.of_effect(&gem.skill_id).filter(|_| !granted) {
                return Ok(of_gem(listed));
            }
            if let Some(effect) = skills.effects.get(&gem.skill_id) {
                return Ok(Socketed { listed: None, effect: Some(effect), name: gem.name_spec.clone(), error: None });
            }
        }
        if let Some(listed) = book.named(gem.name_spec.trim()).filter(|_| !gem.name_spec.trim().is_empty()) {
            return Ok(of_gem(listed));
        }
        let named = (!gem.name_spec.trim().is_empty()).then(|| crate::session::named_gem(skills, self.game(), &gem.name_spec, false));
        let error = named.and_then(|own| own.err()).map(|error| error.to_string());
        Ok(Socketed { listed: None, effect: None, name: gem.name_spec.clone(), error })
    }
}

impl Words {
    pub(crate) fn gem_book(&self, skills: &SkillDatabase, game: Game) -> Result<&GemBook> {
        if let Some(own) = self.gems.get() {
            return Ok(own);
        }
        let words = self.source.as_ref().ok_or_else(|| super::wrong("this engine was started without words to show"))?.gems()?;
        Ok(self.gems.get_or_init(|| GemBook::new(words, skills, game)))
    }
}
