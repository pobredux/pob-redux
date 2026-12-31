//! The build in one answer: what it plays, what it can spend and what it has.

use std::collections::BTreeMap;

use redux_core::{Build, Result};
use redux_data::display_stats::Answered;
use redux_data::skills::GrantedEffectDef;
use serde_json::{json, Value};

use super::gems::ListedGem;
use super::keystones::Profile;
use super::progress::stage_limits;
use super::sidebar::Panel;
use super::skills::{Groups, ShownGroup};
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("build_summary", build_summary)];

/// A support that no skill of its group can use.
pub(super) struct DeadSupport {
    pub group: usize,
    pub gem: String,
    pub reason: String,
}

pub(super) struct SummedSkill {
    pub group: usize,
    pub name: String,
    pub supports: usize,
    pub is_on: bool,
    pub is_granted: bool,
}

/// The summary, with what other commands read from it.
pub(super) struct Summary {
    pub json: Value,
    pub dead: Vec<DeadSupport>,
    pub skills: Vec<SummedSkill>,
    pub active: usize,
    pub main: Option<String>,
    pub main_supports: usize,
}

impl Panel<'_> {
    pub(super) fn has(&self, minion: bool, name: &str) -> bool {
        self.number(minion, name) != Answered::Nothing
    }

    /// A number of the panel, 0 when it has none.
    pub(super) fn value(&self, minion: bool, name: &str) -> f64 {
        if let Answered::Number(own) = self.number(minion, name) { own } else { 0.0 }
    }

    /// The first of these numbers that the panel has.
    pub(super) fn first(&self, minion: bool, names: &[&str]) -> Option<f64> {
        names.iter().find(|name| self.has(minion, name)).map(|name| self.value(minion, name))
    }
}

/// The sentence of a support's description about what it cannot support.
fn stated_limit(description: &str) -> Option<&str> {
    let own = &description[description.find("Cannot support")?..];
    own.find('.').map(|end| &own[..=end])
}

impl ShownGroup<'_> {
    /// The supports that count for the group, and the ones that none of its skills can use.
    fn supports(&self, read: &Read, build: &Build) -> Result<(usize, Vec<DeadSupport>)> {
        let mut dead = Vec::new();
        let mut count = 0;
        let is_used = self.group.enabled && read.is_slot_active(build, self.group);
        for (_, gem, own) in self.gems.iter().filter(|(_, gem, _)| gem.enabled) {
            let Some(listed) = own.listed.filter(|listed| listed.is_support) else { continue };
            let effect = listed.effect(read).filter(|_| is_used);
            match effect.map_or(Ok(None), |effect| self.dead_reason(read, listed, effect, gem.imbued))? {
                Some(reason) => dead.push(DeadSupport { group: self.index + 1, gem: listed.row.name.clone(), reason }),
                None => count += 1,
            }
        }
        Ok((count, dead))
    }

    /// Why no skill of the group can use a support, when none can.
    pub(super) fn dead_reason(&self, read: &Read, listed: &ListedGem, effect: &GrantedEffectDef, imbued: bool) -> Result<Option<String>> {
        if self.skills.is_empty() || self.skills.iter().any(|skill| skill.accepts(read.game(), read.engine.skills(), effect, imbued)) {
            return Ok(None);
        }
        let names: Vec<String> = self.skills.iter().map(|skill| read.skill_name(skill)).collect();
        let texts = &read.engine.words().skill_texts()?.skills;
        let limit = texts.get(&listed.row.effect).and_then(|own| stated_limit(own.description.as_deref()?));
        Ok(Some(format!("{} cannot support {}.{}", listed.row.name, names.join(", "), limit.map(|own| format!(" {own}")).unwrap_or_default())))
    }
}

impl Read<'_> {
    pub(super) fn summary(&self, build: &Build, panel: &Panel, groups: &Groups, profile: &Profile) -> Result<Summary> {
        let spec = self.spec()?;
        let poe2 = self.is_poe2();
        let stat = |name: &str| panel.value(false, name);
        let mut presses: BTreeMap<&str, usize> = BTreeMap::new();
        let (mut dead, mut skills, mut rows) = (Vec::new(), Vec::new(), Vec::new());
        let (mut main, mut main_supports, mut handed_out) = (None, 0, 0);
        for shown in &groups.list {
            let (supports, own_dead) = shown.supports(self, build)?;
            dead.extend(own_dead);
            let played = shown.played(self);
            let chosen = (shown.group.main_active_skill as usize).clamp(1, played.len().max(1));
            let granted_by = self.granted_by(groups, shown.group)?;
            for (place, own) in (1..).zip(played) {
                let is_counted = shown.group.enabled && !matches!(own.press, "granted" | "mercenary");
                if is_counted && own.note.is_some() {
                    handed_out += 1;
                } else if is_counted {
                    *presses.entry(own.press).or_default() += 1;
                }
                let is_main = shown.index == groups.main && place == chosen;
                if is_main {
                    (main, main_supports) = (Some(own.name.clone()), supports);
                }
                rows.push(json!({
                    "group": shown.index + 1, "skill": own.name, "press": own.press, "supports": supports, "enabled": shown.group.enabled,
                    "main": is_main, "grantedBy": granted_by, "granted": own.note,
                }));
                skills.push(SummedSkill { group: shown.index + 1, name: own.name, supports, is_on: shown.group.enabled, is_granted: !granted_by.is_null() });
            }
        }
        let socketed: BTreeMap<&str, usize> = skills.iter().filter(|own| !own.is_granted).map(|own| (own.name.as_str(), own.group)).collect();
        for (row, own) in rows.iter_mut().zip(&skills).filter(|(_, own)| own.is_granted) {
            if let Some(group) = socketed.get(own.name.as_str()) {
                row["duplicateOf"] = json!(group);
            }
        }
        let count = |press: &str| presses.get(press).copied().unwrap_or(0);
        let points = self.points_used(spec)?;
        let extra = self.extra_points()?;
        let level = i64::from(build.level);
        let quests = self.quest_points(&extra, level);
        let from_levels = (level - 1).max(0) as f64;
        let (class, ascendancy) = self.class_names(spec)?;
        let set = build.active_item_set_ref();
        let worn = |kind: &str, place: u32| set.is_some_and(|set| set.slots.get(&format!("{kind} {place}")).is_some_and(|id| build.items.contains_key(id)));
        let is_on = |kind: &str, place: u32| worn(kind, place) && set.is_some_and(|set| set.active_slots.get(&format!("{kind} {place}")) == Some(&true));
        let mut out = json!({
            "characterLevel": level,
            "className": class,
            "ascendancyName": ascendancy,
            "mainSkill": main,
            "mainSkillGroup": build.main_socket_group,
            "mainSkillSupports": main_supports,
            "mainSkillDisabled": null,
            "deadSupports": dead.iter().map(|own| json!({ "group": own.group, "gem": own.gem, "reason": own.reason })).collect::<Vec<_>>(),
            "activeSkills": count("active"),
            "persistentSkills": count("persistent"),
            "triggerSkills": count("trigger"),
            "metaSkills": count("meta"),
            "grantedSkills": handed_out,
            "skills": rows,
            "pointsUsed": points.used,
            "passivePointsSpent": points.spent(),
            "extraPoints": extra.always,
            "pointsAvailableMin": from_levels + quests.low + quests.extra_low,
            "pointsAvailableMax": from_levels + quests.high + quests.extra_high,
            "ascendancyPointsUsed": points.ascendancy,
            "jewelSocketsUsed": points.sockets,
            "requirements": self.requirement_summary(build, panel)?,
            "limits": stage_limits(self)?,
            "totalDPS": panel.first(false, &["CombinedDPS", "TotalDPS"]).unwrap_or(0.0),
            "minionDPS": panel.has_minion().then(|| panel.first(true, &["CombinedDPS", "TotalDPS"])).flatten(),
            "keystones": profile.names,
            "keystoneRules": profile.rules(),
            "identity": null,
        });
        let mut stats = vec![
            ("life", "Life"), ("energyShield", "EnergyShield"), ("mana", "Mana"), ("fireResist", "FireResist"), ("coldResist", "ColdResist"),
            ("lightningResist", "LightningResist"), ("chaosResist", "ChaosResist"), ("str", "Str"), ("dex", "Dex"), ("int", "Int"), ("movementSpeedMod", "MovementSpeedMod"),
        ];
        if poe2 {
            let limit = stat("CharmLimit");
            let equipped = (1..=6).filter(|&place| worn("Charm", place)).count();
            let on = (1..=6).filter(|&place| is_on("Charm", place)).count();
            stats.extend([("spirit", "Spirit"), ("spiritReserved", "SpiritReserved"), ("spiritUnreserved", "SpiritUnreserved"), ("charmLimit", "CharmLimit")]);
            out["weaponSetPointsUsed"] = json!(points.weapon_sets.iter().sum::<u32>());
            out["emptyCharms"] = json!((1..=6).filter(|&place| f64::from(place) <= limit && !worn("Charm", place)).count());
            out["charmsEquipped"] = json!(equipped);
            out["charmsActive"] = json!((on as f64).min(limit));
        } else {
            stats.extend([
                ("manaReserved", "ManaReserved"), ("manaReservedPercent", "ManaReservedPercent"), ("manaUnreserved", "ManaUnreserved"),
                ("lifeReserved", "LifeReserved"), ("lifeReservedPercent", "LifeReservedPercent"), ("lifeUnreserved", "LifeUnreserved"),
            ]);
            out["flasksEquipped"] = json!((1..=5).filter(|&place| worn("Flask", place)).count());
            out["flasksActive"] = json!((1..=5).filter(|&place| is_on("Flask", place)).count());
            let bandit = self.config_text("bandit")?.or_else(|| build.bandit.clone());
            out["bandit"] = json!(if matches!(bandit.as_deref(), Some("None" | "Eramir")) { Some("Kill all".to_string()) } else { bandit });
            out["pantheonMajorGod"] = json!(self.god("pantheonMajorGod", &build.pantheon_major)?);
            out["pantheonMinorGod"] = json!(self.god("pantheonMinorGod", &build.pantheon_minor)?);
        }
        for (name, own) in stats {
            out[name] = json!(stat(own));
        }
        Ok(Summary { json: out, dead, skills, active: count("active"), main, main_supports })
    }

    pub(super) fn god(&self, option: &str, saved: &Option<String>) -> Result<String> {
        let is_chosen = |own: &String| own != "None";
        Ok(self.config_text(option)?.filter(is_chosen).or_else(|| saved.clone().filter(is_chosen)).unwrap_or_else(|| "None".into()))
    }
}

fn build_summary(read: &Read) -> Result<Value> {
    if read.params.get("identity") == Some(&Value::Bool(true)) {
        return Err(super::wrong("the identity of a build is not worked out here yet"));
    }
    let build = read.settled();
    let panel = Panel::new(read, &build)?;
    let groups = read.groups(&build)?;
    let profile = Profile::of(read, &build, &panel, &groups)?;
    Ok(read.summary(&build, &panel, &groups, &profile)?.json)
}
