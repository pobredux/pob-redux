use rayon::prelude::*;
use redux_core::{Build, Gem, Result, SocketGroup};
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("gem_toggle_dps", gem_toggle_dps), ("skill_choice_damage", skill_choice_damage)];

impl Read<'_> {
    /// The place of the socket group that a command names.
    pub(super) fn group_place(&self, build: &Build) -> Result<usize> {
        let unknown = || super::wrong(format!("unknown socket group index {}", self.params.get("groupIndex").map_or("nil".into(), Value::to_string)));
        let place = self.param_number("groupIndex").and_then(|own| (own as usize).checked_sub(1)).ok_or_else(unknown)?;
        build.active_skill_set_ref().and_then(|set| set.groups.get(place)).map(|_| place).ok_or_else(unknown)
    }

    /// The damage of a build in the stat a player sorts gems by; a minion's own damage stands for its skill.
    fn damage_of(&self, build: &Build, stat: &str) -> Result<f64> {
        if stat == "FullDPS" {
            self.engine.calculates_mercenary(build)?;
            return Ok(self.engine.full_dps(build).map_or(0.0, |full| full.total));
        }
        let view = self.engine.view_of(build)?;
        let of_minion = view.outputs.minion.as_ref().and_then(|minion| minion.get("CombinedDPS"));
        Ok(of_minion.or_else(|| view.outputs.player.get(stat)).unwrap_or(0.0))
    }
}

/// The damage of a build with each gem that a group could still take, and without any.
pub(super) struct Ranking {
    pub base: f64,
    pub with: FxHashMap<String, f64>,
}

impl Ranking {
    pub fn gain(&self, gem: &str) -> Option<f64> {
        self.with.get(gem).map(|own| own - self.base)
    }
}

impl Read<'_> {
    pub(super) fn ranking(&self, build: &Build, place: usize, stat: &str) -> Result<Ranking> {
        let skills = self.engine.skills();
        let group = &build.active_skill_set_ref().ok_or_else(|| super::wrong("the build has no skill set"))?.groups[place];
        let shown = self.shown_skills(build, place, group);
        let quality = self.default_quality();
        let mut candidates = Vec::new();
        let book = self.gem_book()?;
        for gem in book.gems.values() {
            let Some(own) = gem.effect(self).filter(|own| !own.hidden) else { continue };
            let is_scored = match own.support {
                true => shown.iter().any(|skill| skill.accepts(self.game(), skills, own, false)),
                false => own.has_global_effect() || book.skills.get(&own.id).is_some_and(|words| words.has_global_effect),
            };
            if is_scored {
                let level = self.default_level(gem);
                let added = Gem {
                    gem_id: gem.row.game_id.clone(),
                    variant_id: gem.row.variant.clone(),
                    skill_id: gem.row.effect.clone(),
                    name_spec: gem.row.name.clone(),
                    level,
                    quality,
                    count: 1,
                    enabled: true,
                    enable_global: [true, true],
                    ..Gem::default()
                };
                candidates.push((gem.id.clone(), added));
            }
        }
        let base = self.damage_of(build, stat)?;
        let scored = |(id, gem): (String, Gem)| Ok((id, self.damage_of(&changed(build, place, |group| group.gems.push(gem)), stat)?));
        let with = self.engine.with_calc_threads(|| candidates.into_par_iter().map(scored).collect::<Result<FxHashMap<_, _>>>())??;
        Ok(Ranking { base, with })
    }
}

fn changed(build: &Build, place: usize, change: impl FnOnce(&mut SocketGroup)) -> Build {
    let mut out = build.clone();
    let active = out.active_skill_set;
    let set = out.skill_sets.iter_mut().find(|set| set.id == active);
    if let Some(group) = set.and_then(|set| set.groups.get_mut(place)) {
        change(group);
    }
    out
}

/// What each socketed gem is worth: the damage it adds, or would add when it is off.
fn gem_toggle_dps(read: &Read) -> Result<Value> {
    let build = read.settled();
    let place = read.group_place(&build)?;
    let stat = read.unread_attr("Skills", "sortGemsByDPSField").unwrap_or("CombinedDPS");
    let base = read.damage_of(&build, stat)?;
    let group = &build.active_skill_set_ref().ok_or_else(|| super::wrong("the build has no skill set"))?.groups[place];
    let mut toggles = Vec::new();
    for (index, (at, gem)) in group.gems.iter().enumerate().filter(|(_, gem)| !gem.imbued).enumerate() {
        if read.socketed(group, index, gem)?.listed.is_some() {
            toggles.push((index + 1, at, gem.enabled));
        }
    }
    let worth = |&(index, at, enabled): &(usize, usize, bool)| {
        let other = changed(&build, place, |group| group.gems[at].enabled = !enabled);
        let gain = read.damage_of(&other, stat)? - base;
        Ok(json!({ "index": index, "worth": if enabled { -gain } else { gain } }))
    };
    let gems = read.engine.with_calc_threads(|| toggles.par_iter().map(worth).collect::<Result<Vec<_>>>())??;
    Ok(json!({ "field": stat, "base": base, "gems": gems, "rev": read.session.rev }))
}

/// What the chosen skill of a group deals on each of its stat sets and parts.
fn skill_choice_damage(read: &Read) -> Result<Value> {
    let build = read.settled();
    let place = read.group_place(&build)?;
    let mut out = json!({ "statSets": [], "parts": [], "rev": read.session.rev });
    let group = &build.active_skill_set_ref().ok_or_else(|| super::wrong("the build has no skill set"))?.groups[place];
    let shown = read.shown_skills(&build, place, group);
    let Some(skill) = shown.get(group.main_active_skill.max(1) as usize - 1) else { return Ok(out) };
    let words = read.gem_book()?.skills.get(&skill.effect);
    let measured = |change: &dyn Fn(&mut SocketGroup)| -> Result<Value> {
        let mut own = changed(&build, place, |group| change(group));
        own.main_socket_group = place as u32 + 1;
        let view = read.engine.view_of(&own)?;
        let minion = read.engine.minion_of(&view);
        let per_hit = minion.as_ref().map_or(view.base.skill.show_average, |(base, _)| base.skill.show_average);
        let damage = minion.and_then(|(_, own)| own.get("CombinedDPS")).or_else(|| view.outputs.player.get("CombinedDPS"));
        Ok(json!({ "damage": damage.unwrap_or(0.0), "perHit": per_hit }))
    };
    let numbered = |count: usize, change: &dyn Fn(&mut SocketGroup, u32)| -> Result<Vec<Value>> {
        let choices = 1..=if count > 1 { count as u32 } else { 0 };
        choices
            .map(|index| {
                let mut row = measured(&|group| change(group, index))?;
                row["index"] = index.into();
                Ok(row)
            })
            .collect()
    };
    out["statSets"] = json!(numbered(words.map_or(0, |own| own.stat_sets.len()), &|group, index| {
        let sets = &mut group.gems[skill.gem].stat_sets;
        sets.retain(|(own, _)| *own != skill.effect);
        sets.push((skill.effect.clone(), index));
    })?);
    out["parts"] = json!(numbered(words.map_or(0, |own| own.parts.len()), &|group, index| group.gems[skill.gem].skill_part = Some(index))?);
    Ok(out)
}
