//! What a build lives on and which of its stats its damage grows with.

use redux_core::{Build, ConfigSet, CustomModBlock, Result};

use super::keystones::Profile;
use super::sidebar::Panel;
use super::Read;
use crate::bridge::power::Weights;

const LINES: [(&str, &str); 9] = [
    ("Str", "to Strength"),
    ("Dex", "to Dexterity"),
    ("Int", "to Intelligence"),
    ("Mana", "to maximum Mana"),
    ("Life", "to maximum Life"),
    ("EnergyShield", "to maximum Energy Shield"),
    ("Armour", "to Armour"),
    ("Evasion", "to Evasion Rating"),
    ("Accuracy", "to Accuracy Rating"),
];
/// The least share of its own growth that a stat must give in damage to count.
const LEAST: f64 = 0.3;
pub(super) const MINIONS: [&str; 2] = ["Minion", "CreatesMinion"];

pub(crate) fn with_line(build: &Build, line: String) -> Build {
    let mut out = build.clone();
    let place = out.config_sets.iter().position(|set| set.id == out.active_config_set).unwrap_or(0);
    if out.config_sets.is_empty() {
        out.config_sets.push(ConfigSet::default());
    }
    out.config_sets[place].custom_mods.push(CustomModBlock { title: String::new(), enabled: true, text: line });
    out
}

impl Read<'_> {
    pub(super) fn main_skill_is(&self, build: &Build, kinds: &[&str]) -> bool {
        let place = build.main_group_index();
        let group = build.active_skill_set_ref().and_then(|set| set.groups.get(place));
        let skill = group.and_then(|group| self.shown_skills(build, place, group).into_iter().nth(group.main_active_skill.max(1) as usize - 1));
        let effect = skill.and_then(|skill| self.engine.skills().effects.get(&skill.effect));
        effect.is_some_and(|own| own.skill_types.iter().any(|kind| kinds.contains(&kind.as_str())))
    }

    pub(super) fn es_is_the_pool(panel: &Panel, profile: &Profile) -> bool {
        profile.chaos_immune || panel.value(false, "EnergyShield") >= panel.value(false, "Life") * 1.5
    }

    /// The stats that raise the damage of the build both when they grow and when they shrink.
    pub(super) fn stacks(&self, build: &Build, panel: &Panel, profile: &Profile) -> Result<Vec<&'static str>> {
        let engine = self.engine;
        let minions = self.main_skill_is(build, &MINIONS);
        let dps = |build: &Build| {
            let out = engine.calculate_build(build);
            if minions { out.minion.as_deref().map_or(0.0, |own| own.combined_dps) } else { out.combined_dps }
        };
        let before = engine.with_calc_threads(|| dps(build))?;
        if before <= 0.0 {
            return Ok(Vec::new());
        }
        let hits = panel.value(false, "HitChance") >= 99.0 || profile.amazon_crit || profile.undeniable;
        let counts = |name: &str| match name {
            "Life" => !profile.chaos_immune,
            "EnergyShield" => !profile.no_es,
            "Mana" => !profile.no_mana,
            "Accuracy" => hits,
            _ => true,
        };
        let grows = |&(name, words): &(&'static str, &str)| {
            let have = panel.value(false, name);
            if !counts(name) || have <= 0.0 {
                return None;
            }
            let step = (have * 0.1 + 0.5).floor().max(10.0);
            let change = |sign: f64| (dps(&with_line(build, format!("{:+} {words}", sign * step))) - before) / before * have / step;
            let gain = change(1.0);
            (gain >= LEAST && -change(-1.0) >= LEAST).then_some(name)
        };
        engine.with_calc_threads(|| {
            use rayon::prelude::*;
            LINES.par_iter().filter_map(grows).collect()
        })
    }

    pub(super) fn weights(&self, build: &Build) -> Result<Weights> {
        let panel = Panel::new(self, build)?;
        let profile = Profile::of(self, build, &panel, &self.groups(build)?)?;
        Ok(Weights {
            es_is_the_pool: Self::es_is_the_pool(&panel, &profile),
            wants_low_lightning_resist: profile.doryani_prototype,
            stacks: self.stacks(build, &panel, &profile)?,
        })
    }
}
