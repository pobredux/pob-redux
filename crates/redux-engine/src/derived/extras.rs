use redux_calc::{CalcOutput, CalcedBase};
use redux_core::Game;
use redux_mods::{ModFlags, ModParser};

use super::compared::{repeats, Shown};
use super::Character;
use crate::outputs::CalcedView;

const TOTEM_PLACEMENT_TIME: f64 = 0.6;
const SERVER_TICK_RATE: f64 = 1.0 / 0.033;
const TRAP_THROWING_TIME: f64 = 0.6;
const BALLISTA_PLACEMENT_TIME: f64 = 0.5;

pub(super) fn totem_placement_time(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    if !base.skill.flags.contains(ModFlags::TOTEM) {
        return None;
    }
    let time = if base.skill.is_ballista && base.game == Game::Poe1 { BALLISTA_PLACEMENT_TIME } else { TOTEM_PLACEMENT_TIME };
    Some(time / read.scale(&["TotemPlacementSpeed"]) / out.action_speed_mod).filter(|time| time.is_finite())
}

/// The cooldown of a skill that something else sets off.
pub(super) fn unused_cooldown(read: &Character, base: &CalcedBase) -> Option<f64> {
    let skill = &base.skill;
    let added = read.base("CooldownRecovery");
    if read.known.get("StepCooldown").is_some() || skill.own_cooldown.is_none() && added == 0.0 {
        return None;
    }
    let cooldown = read.fixed("CooldownRecovery").unwrap_or_else(|| (skill.own_cooldown.unwrap_or(0.0) + added) / read.scale(&["CooldownRecovery"]));
    let keeps_uses = skill.stored_uses > 1.0 || read.base("AdditionalCooldownUses") > 0.0;
    Some(if keeps_uses { cooldown } else { (cooldown * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE }).filter(|own| own.is_finite())
}

/// A mine that throws traps has the time and the number of both.
pub(super) fn traps_of_mines(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Vec<(&'static str, f64)> {
    let skill = &base.skill;
    if !skill.flags.contains(ModFlags::MINE) || !skill.flags.contains(ModFlags::TRAP) {
        return Vec::new();
    }
    let speed = read.scale(&["TrapThrowingSpeed"]) * out.action_speed_mod / TRAP_THROWING_TIME / read.more(&["SkillTrapThrowingTime"]);
    let count = read.fixed("TrapThrowCount").unwrap_or_else(|| if skill.own_cooldown.is_some() { 1.0 } else { (1.0 + read.base("TrapThrowCount")) * read.scale(&["TrapThrowCount"]) });
    let mines = [("MineLayingTime", "StepThrowTime"), ("MineThrowCount", "StepThrowCount")];
    let mines = mines.into_iter().filter_map(|(name, step)| Some((name, read.known.get(step)?)));
    mines.chain([("TrapThrowingTime", 1.0 / speed.min(SERVER_TICK_RATE)), ("TrapThrowCount", count)]).collect()
}

/// How often PoB charges the cost of placing a totem.
pub(super) fn totem_uses(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    let has_rate = out.speed > 0.0 || read.known.get("StepCooldown").is_some();
    let time = totem_placement_time(read, base, out)?;
    Some(if has_rate { 1.0 / time / (1.0 + repeats(read, &base.skill)) } else { 0.0 })
}

impl Shown {
    pub(crate) fn add_decay(&mut self, [inflicted, uptime]: [f64; 2]) {
        self.add_sidebar_number("DecayInflictedTotal", inflicted);
        self.add_sidebar_number("DecayUptimeRatio", uptime * 100.0);
    }

    pub(crate) fn add_minion_limit(&mut self, view: &CalcedView, names: &ModParser, limit: &str) {
        let known = &view.outputs.player;
        let Some(context) = known.context.clone() else { return };
        let read = Character { names, store: view.base.mod_db.overlay(&[]), context, known, for_skill: true };
        let own = |name: &str| read.base(name) * read.scale(&[name]);
        let most = read.fixed(limit).unwrap_or_else(|| match view.base.game {
            Game::Poe1 => own(limit) * read.more(&["ActiveMinionLimit"]),
            Game::Poe2 => own(limit) + own("ActiveMinionLimit"),
        });
        self.add_sidebar_number("ActiveMinionLimit", (most + 1e-9).floor());
    }
}
