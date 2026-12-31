use redux_calc::CalcedBase;
use redux_core::{Game, Result};
use redux_data::line_uses::{implied_enemy_conditions, is_on_enemy, Use};
use redux_data::skills::{GrantedEffectDef, SkillModMapping, SkillModTag};
use redux_mods::{CondId, ModTag, ModType, Modifier, NoopBreakdown, StatId};
use rustc_hash::FxHashSet;
use serde_json::{json, Map, Value};

use super::sets::json_of;
use super::{Answer, Read};
use redux_data::words::default_in;

pub(super) const METHODS: &[(&str, Answer)] = &[("config_visibility", config_visibility)];

/// Where the calculation keeps what a god of the Pantheon gives.
const PANTHEON_SOURCE: u32 = 700_000;

/// Everything the modifiers and skills of a build are about.
#[derive(Default)]
struct Used {
    uses: FxHashSet<Use>,
    conditions: FxHashSet<CondId>,
    minion_conditions: FxHashSet<CondId>,
    stats: FxHashSet<StatId>,
    modifiers: FxHashSet<StatId>,
    skills: FxHashSet<String>,
    skill_types: FxHashSet<String>,
    skill_flags: FxHashSet<String>,
    skill_data: FxHashSet<String>,
    main_flags: FxHashSet<String>,
    /// What the lines, the main skill and the buffs of every skill are about.
    main_uses: FxHashSet<Use>,
    has_minion: bool,
}

impl Used {
    fn add_use(&mut self, own: &Use) {
        let own = match own {
            Use::Minion(_) if !self.has_minion => return,
            Use::Minion(own) => own,
            own => own,
        };
        if let Use::Modifier(name) = own {
            self.uses.extend(implied_enemy_conditions(name).map(|name| Use::EnemyCondition(name.into())));
        }
        self.uses.insert(own.clone());
    }

    fn add_condition(&mut self, name: &str) {
        self.uses.insert(match name.strip_prefix("Enemy") {
            Some(own) => Use::EnemyCondition(own.into()),
            None => Use::Condition(name.into()),
        });
    }

    /// The table of uses also knows whose multiplier a modifier counts, so its answer goes first.
    fn add_mapping(&mut self, mapping: &SkillModMapping, is_known: bool) {
        let mut is_enemy = false;
        let tags = match mapping {
            SkillModMapping::Mod { name, tags, global_effect, .. } | SkillModMapping::Flag { name, tags, global_effect } => {
                is_enemy = global_effect.as_deref().is_some_and(is_on_enemy);
                if global_effect.is_some() {
                    self.main_uses.insert(Use::Modifier(name.clone()));
                }
                self.add_use(&Use::Modifier(name.clone()));
                tags
            }
            SkillModMapping::SkillData { key, tags, .. } => {
                self.skill_data.insert(key.clone());
                tags
            }
            SkillModMapping::GemProperty { .. } => return,
        };
        for tag in tags {
            match tag {
                SkillModTag::Condition { var, .. } if is_enemy => {
                    self.uses.insert(Use::EnemyCondition(var.clone()));
                }
                SkillModTag::Condition { var, .. } => self.add_condition(var),
                SkillModTag::AnyCondition { vars, .. } => vars.iter().for_each(|var| self.add_condition(var)),
                SkillModTag::Multiplier { .. } | SkillModTag::MultiplierThreshold { .. } | SkillModTag::InverseMultiplier { .. } | SkillModTag::PerStat { .. } | SkillModTag::StatThreshold { .. } if is_known => {}
                SkillModTag::Multiplier { var, .. } | SkillModTag::MultiplierThreshold { var, .. } | SkillModTag::InverseMultiplier { var } => {
                    self.uses.insert(Use::Multiplier(var.clone()));
                }
                SkillModTag::PerStat { stat, .. } | SkillModTag::StatThreshold { stat, .. } => {
                    self.uses.insert(Use::Stat(stat.clone()));
                }
                SkillModTag::DistanceRamp { .. } => {
                    self.uses.insert(Use::Tag("DistanceRamp".into()));
                }
                _ => {}
            }
        }
    }

    /// What a skill of a minion is about, whose own multipliers and stats show no option.
    fn add_minion_use(&mut self, own: &Use) {
        match own {
            Use::Condition(name) => { self.uses.insert(Use::MinionCondition(name.clone())); }
            Use::Multiplier(_) | Use::Stat(_) => {}
            own => self.add_use(own),
        }
    }

    /// The modifiers that a line no table knows is read as.
    fn add_modifiers(&mut self, own: &[Modifier]) {
        for modifier in own {
            let on_minion = modifier.stat.minion_stat().is_some();
            self.modifiers.insert(modifier.stat);
            for tag in &modifier.tags {
                match *tag {
                    ModTag::Condition { id, .. } if on_minion => { self.minion_conditions.insert(id); }
                    ModTag::Condition { id, .. } => { self.conditions.insert(id); }
                    ModTag::Multiplier { stat, .. } | ModTag::StatThreshold { stat, .. } => { self.stats.insert(stat); }
                    _ => {}
                }
            }
        }
    }
}

/// The names an option lists under one of its rules.
fn listed<'a>(row: &'a Map<String, Value>, rule: &str) -> Option<Vec<&'a str>> {
    Some(match row.get(rule)? {
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
        one => one.as_str().into_iter().collect(),
    })
}

struct Shown<'a> {
    read: &'a Read<'a>,
    base: &'a CalcedBase,
    used: Used,
}

impl Shown<'_> {
    fn uses_condition(&self, name: &str) -> bool {
        let id = self.read.engine.parser().cond_id(name);
        self.used.uses.contains(&Use::Condition(name.into())) || id.is_some_and(|id| self.used.conditions.contains(&id))
    }

    fn uses_enemy_condition(&self, name: &str) -> bool {
        let id = self.read.engine.parser().cond_id(&format!("Enemy{name}"));
        self.used.uses.contains(&Use::EnemyCondition(name.into())) || id.is_some_and(|id| self.used.conditions.contains(&id))
    }

    fn uses_minion_condition(&self, name: &str) -> bool {
        let id = self.read.engine.parser().cond_id(name);
        self.used.uses.contains(&Use::MinionCondition(name.into())) || id.is_some_and(|id| self.used.minion_conditions.contains(&id))
    }

    fn uses_multiplier(&self, name: &str) -> bool {
        let id = self.read.engine.parser().named_multiplier(name);
        self.used.uses.contains(&Use::Multiplier(name.into())) || id.is_some_and(|id| self.used.stats.contains(&id))
    }

    fn uses_modifier(&self, name: &str) -> bool {
        let ids = self.read.engine.parser().resolve_pob_stat(name, None);
        let by_loyalty = name == "TakenFromCompanionBeforeYou" && self.used.skill_data.contains("loyaltyRedirect");
        by_loyalty || self.used.uses.contains(&Use::Modifier(name.into())) || ids.iter().any(|id| self.used.modifiers.contains(id))
    }

    /// A flag of the main skill or of the character.
    fn has_flag(&self, name: &str) -> bool {
        let parser = self.read.engine.parser();
        if name == "Condition:CanSprint" {
            return !parser.cond_id("CannotSprint").is_some_and(|id| self.base.ctx.condition(id));
        }
        if name == "chaining" {
            return self.used.main_flags.contains("projectile") && !self.used.main_flags.contains("melee");
        }
        if name == "piercing" {
            let parser = self.read.engine.parser();
            let store = self.base.mod_db.overlay(&[]);
            let on = |name: &str| parser.resolve_pob_stat(name, None).into_iter().any(|stat| store.flag(stat, &self.base.ctx));
            let sum = |name: &str| parser.resolve_pob_stat(name, None).into_iter().map(|stat| store.sum(ModType::Base, stat, &self.base.ctx, &mut NoopBreakdown)).sum::<f64>();
            return self.used.main_flags.contains("projectile") && !on("CannotPierce") && (on("PierceAllTargets") || sum("PierceCount") + sum("PierceChance") > 0.0);
        }
        if name == "forking" {
            return self.used.main_flags.contains("projectile") && self.has_flag("ForkOnce");
        }
        let uses = |name: &str| self.used.uses.contains(&Use::Modifier(name.into()));
        let main_uses = |name: &str| self.used.main_uses.contains(&Use::Modifier(name.into()));
        let exposure = name.strip_suffix("Exposure").and_then(|name| name.strip_prefix("Condition:CanApply").or(name.strip_prefix("apply")));
        if let Some(element) = exposure {
            return uses(&format!("{element}ExposureChance")) || uses("InflictExposure");
        }
        if let Some(ailment) = name.strip_prefix("inflict") {
            return self.used.main_flags.contains("hit") && self.can_inflict(ailment);
        }
        let changes = |names: &[&str]| names.iter().any(|name| self.uses_modifier(name));
        match name {
            "impale" => return self.used.main_flags.contains("hit") && changes(&["ImpaleChance"]),
            "randomPhys" => return changes(&["PhysicalDamageGainAsRandom", "PhysicalDamageConvertToRandom", "PhysicalDamageGainAsColdOrLightning", "DamageGainAsRandom"]),
            "Condition:CreatesShades" if self.used.skill_types.contains("CreatesShades") => return true,
            "Condition:HaveMercenary" if self.used.skills.contains("Order: To me!") => return true,
            "CanParry" | "ApplyCriticalWeakness" if uses(name) => return true,
            "DecayInteraction" => return uses("DecayInflictedPerSecond") || ["decayPerSecond", "decayRemovedPerSecond"].iter().any(|key| self.used.skill_data.contains(*key)),
            _ => {}
        }
        let condition = name.strip_prefix("Condition:").and_then(|name| parser.cond_id(name));
        if condition.is_some_and(|id| self.base.ctx.condition(id)) {
            return true;
        }
        let stats = parser.resolve_pob_stat(name, None).into_iter().chain(parser.condition_flag(name));
        let store = self.base.mod_db.overlay(&[]);
        let mut known = false;
        let is_on = stats.inspect(|_| known = true).any(|stat| store.flag(stat, &self.base.ctx));
        is_on || self.used.main_flags.contains(name) || !known && main_uses(name)
    }

    /// Hits of the main skill can inflict Scorch, Brittle or Sap.
    fn can_inflict(&self, ailment: &str) -> bool {
        let parser = self.read.engine.parser();
        let (store, ctx) = (self.base.mod_db.overlay(&[]), &self.base.ctx);
        let named = |name: &str| parser.resolve_pob_stat(name, None);
        let is_on = |name: &str| named(name).into_iter().any(|stat| store.flag(stat, ctx));
        self.uses_modifier(&format!("Enemy{ailment}Chance")) || is_on("CritAlwaysAltAilments") && !is_on("NeverCrit") || ailment == "Scorch" && is_on("IgniteCanScorch")
    }

    fn is_implied(&self, row: &Map<String, Value>) -> bool {
        let any = |rule: &str, uses: &dyn Fn(&str) -> bool| listed(row, rule).is_some_and(|names| names.into_iter().any(uses));
        any("implyCondList", &|name| self.uses_condition(name))
            || any("implyCond", &|name| self.uses_condition(name))
            || any("implyMinionCond", &|name| self.uses_minion_condition(name))
            || any("implyEnemyCond", &|name| self.uses_enemy_condition(name))
    }

    fn is_set(&self, option: &str) -> Result<bool> {
        Ok(self.read.config_value(option)?.is_some_and(|value| !value.is_null() && value != Value::Bool(false)))
    }

    fn has_skill(&self, name: &str, with_transfigured: bool) -> Result<bool> {
        if !with_transfigured {
            return Ok(self.used.skills.contains(name));
        }
        let book = self.read.gem_book()?;
        let game_id = |name: &str| book.gems.values().find(|gem| !gem.is_mercenary && gem.row.name.eq_ignore_ascii_case(name)).map(|gem| gem.row.game_id.as_str());
        let Some(wanted) = game_id(name) else { return Ok(false) };
        Ok(self.used.skills.iter().any(|own| game_id(own) == Some(wanted)))
    }

    /// An option that somebody changed stays in the list.
    fn is_changed(&self, row: &Map<String, Value>, var: &str) -> bool {
        let set = self.read.build.active_config_set_ref();
        let Some(own) = set.and_then(|set| set.inputs.get(var)).map(json_of).or_else(|| default_in(row).cloned()) else { return false };
        if ["impaleExtractionCount", "multiplierImpalesOnEnemy"].contains(&var) {
            return true;
        }
        let placeholder = set.and_then(|set| set.placeholders.get(var)).map(json_of).or_else(|| row.get("defaultPlaceholderState").cloned());
        let kind = row.get("type").and_then(Value::as_str);
        let first = || row.get("list").and_then(|list| list.get(0)?.get("val").cloned());
        let default = placeholder.or_else(|| if kind == Some("list") { default_in(row).cloned().or_else(first) } else { row.get("defaultState").cloned() });
        let default = default.unwrap_or_else(|| match own {
            Value::Number(_) => json!(0.0),
            Value::Bool(_) => json!(false),
            _ => json!(""),
        });
        match (own.as_f64(), default.as_f64()) {
            (Some(own), Some(default)) => own != default,
            _ => own != default,
        }
    }

    fn is_shown(&self, row: &Map<String, Value>, var: &str) -> Result<bool> {
        let used = &self.used;
        let implied = self.is_set(var)? && self.is_implied(row);
        let passes = |rule: &str, can_imply: bool, holds: &dyn Fn(&str) -> bool| listed(row, rule).is_none_or(|names| can_imply && implied && !names.is_empty() || names.into_iter().any(holds));
        if let Some(names) = listed(row, "ifOption") {
            let mut any = false;
            for name in names {
                any |= self.is_set(name)?;
            }
            if !any {
                return Ok(false);
            }
        }
        if let Some(names) = listed(row, "ifSkill") {
            let with_transfigured = row.get("includeTransfigured") == Some(&Value::Bool(true));
            let mut any = false;
            for name in names {
                any |= self.has_skill(name, with_transfigured)?;
            }
            if !any {
                return Ok(false);
            }
        }
        Ok(passes("ifCond", true, &|name| self.uses_condition(name))
            && passes("ifMinionCond", true, &|name| self.uses_minion_condition(name))
            && passes("ifEnemyCond", true, &|name| self.uses_enemy_condition(name))
            && passes("ifMult", true, &|name| self.uses_multiplier(name))
            && passes("ifEnemyMult", true, &|name| used.uses.contains(&Use::EnemyMultiplier(name.into())))
            && passes("ifStat", true, &|name| used.uses.contains(&Use::Stat(name.into())) || used.uses.contains(&Use::EnemyMultiplier(name.into())))
            && passes("ifEnemyStat", true, &|name| used.uses.contains(&Use::EnemyStat(name.into())))
            && passes("ifTagType", true, &|name| used.uses.contains(&Use::Tag(name.into())))
            && passes("ifMod", true, &|name| self.uses_modifier(name))
            && passes("ifCondTrue", false, &|name| self.read.engine.parser().cond_id(name).is_some_and(|id| self.base.ctx.condition(id)))
            && passes("ifFlag", false, &|name| self.has_flag(name))
            && passes("ifPlayerFlag", false, &|name| !used.has_minion && self.has_flag(name))
            && passes("ifMinionFlag", false, &|name| {
                let parser = self.read.engine.parser();
                let stats: Vec<_> = parser.resolve_pob_stat(name, None).into_iter().chain(parser.condition_flag(name)).collect();
                self.base.minion.is_some() && used.main_uses.contains(&Use::Modifier(name.into())) || self.base.minion.as_ref().is_some_and(|minion| stats.iter().any(|&stat| minion.base.mod_db.overlay(&[]).flag(stat, &minion.base.ctx)))
            })
            && passes("ifSkillType", false, &|name| used.skill_types.contains(name))
            && passes("ifSkillFlag", false, &|name| used.skill_flags.contains(name))
            && passes("ifSkillData", false, &|name| used.skill_data.contains(name)))
    }
}

impl Read<'_> {
    fn used(&self, base: &CalcedBase) -> Result<Used> {
        let mut used = Used { has_minion: base.minion.is_some(), ..Used::default() };
        if self.is_poe2() {
            used.add_condition("StunnedRecently");
        }
        let of_gods: Vec<Modifier> = base.mod_db.every().filter(|own| own.source_id == PANTHEON_SOURCE).cloned().collect();
        used.add_modifiers(&of_gods);
        if let Some(minion) = &base.minion {
            used.modifiers.extend(minion.base.mod_db.every().map(|own| own.stat));
        }
        let build = self.settled();
        let known = self.engine.words().line_uses()?;
        let god = |option: &str, saved: &Option<String>| -> Result<_> { Ok(self.config_text(option)?.or_else(|| saved.clone())) };
        let gods = [god("pantheonMajorGod", &build.pantheon_major)?, god("pantheonMinorGod", &build.pantheon_minor)?];
        let gods = gods.iter().flatten().filter_map(|god| known.gods.get(god)).flatten().cloned();
        let on = self.shown_tree()?;
        let granted: Vec<String> = self.granted_passives(on.tree)?.into_iter().filter_map(|id| on.node(id)).flat_map(|node| node.lines).collect();
        let lines: Vec<String> = self.active_lines(&build)?.into_iter().chain(granted).chain(gods).collect();
        for (at, line) in lines.iter().enumerate() {
            let joined = || (2..=3).filter_map(|count| known.of_line(&lines.get(at..at + count)?.join(" "))).next();
            match known.of_line(line) {
                Some(uses) => uses.for_each(|own| used.add_use(own)),
                None => match joined() {
                    Some(uses) => uses.for_each(|own| used.add_use(own)),
                    None => used.add_modifiers(&self.engine.parser().parse_line(line, 1).mods),
                },
            }
        }
        used.main_uses = used.uses.clone();
        let skills = self.engine.skills();
        let main = build.main_group_index();
        let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        for (index, group) in groups.iter().enumerate() {
            let is_poe2 = self.game() == Game::Poe2;
            for (place, skill) in self.shown_skills(&build, index, group).iter().enumerate() {
                let is_main = index == main && place + 1 == group.main_active_skill.max(1) as usize;
                let Some((effect, gem)) = skills.effects.get(&skill.effect).zip(group.gems.get(skill.gem)) else { continue };
                let supports: Vec<&GrantedEffectDef> = skill.supports.iter().filter_map(|id| skills.effects.get(id)).collect();
                for own in supports.iter().copied().chain([effect]) {
                    used.skills.insert(own.name.clone());
                    if own.name.contains("{0}") {
                        used.skills.insert(own.id.clone());
                    }
                    let chosen = gem.stat_sets.iter().find(|(id, _)| is_poe2 && *id == own.id);
                    let set = chosen.map_or_else(|| own.default_stat_set(), |&(_, set)| set);
                    let (stats, _) = skills.eval_stat_set_stats(self.game(), own, set, gem.level.max(1), gem.quality.max(1), build.level);
                    known.of_skill(&own.id, stats.keys()).for_each(|own| used.add_use(own));
                    for stat in stats.keys() {
                        let is_known = known.of_skill(&own.id, std::iter::once(stat)).next().is_some();
                        skills.stat_mappings(own, stat).into_iter().flatten().for_each(|mapping| used.add_mapping(mapping, is_known));
                    }
                    own.base_mods_of(set).for_each(|mapping| used.add_mapping(mapping, false));
                    if is_main {
                        used.main_uses.extend(known.of_skill(&own.id, stats.keys()).cloned());
                    }
                }
                for own in skill.minion_skills.iter().filter_map(|id| skills.effects.get(id)) {
                    let (stats, _) = skills.eval_skill_stats(self.game(), own, 1, 0, build.level);
                    known.of_skill(&own.id, stats.keys()).for_each(|own| used.add_minion_use(own));
                }
                used.skills.extend(skill.minion_skills.iter().cloned());
                let flags = || effect.base_flags.iter().chain(supports.iter().flat_map(|own| &own.add_flags)).cloned();
                used.skill_flags.extend(flags());
                used.skill_types.extend(effect.skill_types.iter().chain(supports.iter().flat_map(|own| &own.add_skill_types)).cloned());
                if is_main {
                    used.main_flags.extend(flags());
                    let hits = effect.skill_types.iter().any(|kind| ["Attack", "Damage", "Projectile"].contains(&kind.as_str()));
                    used.main_flags.extend(hits.then(|| "hit".to_string()));
                    used.main_flags.extend(skill.minion.is_some().then(|| "haveMinion".to_string()));
                }
            }
        }
        if self.game() == Game::Poe1 && used.uses.contains(&Use::Modifier("ShockedGroundEffect".into())) {
            used.uses.insert(Use::EnemyCondition("OnShockedGround".into()));
        }
        Ok(used)
    }
}

fn config_visibility(read: &Read) -> Result<Value> {
    let (visibility, sources) = read.engine.with_base(Clone::clone).and_then(|base| {
        let shown = Shown { read, used: read.used(&base)?, base: &base };
        let mut out = Map::new();
        for row in &read.engine.words().config()?.0 {
            if let Some(var) = row.get("var").and_then(Value::as_str) {
                out.insert(var.to_string(), (shown.is_shown(row, var)? || !row.contains_key("hideIfInvalid") && shown.is_changed(row, var)).into());
            }
        }
        let impales = shown.used.uses.contains(&Use::Modifier("ImpaleChance".into()));
        Ok((out, (read.is_poe2() && !impales).then(|| json!([{ "val": "", "label": "None" }]))))
    })?;
    Ok(json!({ "visibility": visibility, "lists": { "impaleSource": sources }, "rev": read.session.rev }))
}
