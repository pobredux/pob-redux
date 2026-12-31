use redux_calc::{CalcOutput, CalcedBase};
use redux_core::Game;
use redux_mods::{ModFlags, ModParser};

use super::compared::{repeats, Shown};
use super::Character;
use crate::outputs::CalcedView;

const TOTEM_PLACEMENT_TIME: f64 = 0.6;
const BALLISTA_PLACEMENT_TIME: f64 = 0.5;

pub(super) fn totem_placement_time(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    if !base.skill.flags.contains(ModFlags::TOTEM) {
        return None;
    }
    let is_ballista = base.game == Game::Poe1 && read.condition("BallistaSkill");
    let time = if is_ballista { BALLISTA_PLACEMENT_TIME } else { TOTEM_PLACEMENT_TIME };
    Some(time / read.scale(&["TotemPlacementSpeed"]) / out.action_speed_mod).filter(|time| time.is_finite())
}

/// How often PoB charges the cost of placing a totem.
pub(super) fn totem_uses(read: &Character, base: &CalcedBase, out: &CalcOutput) -> Option<f64> {
    let has_rate = out.speed > 0.0 || read.known.get("StepCooldown").is_some();
    let time = totem_placement_time(read, base, out)?;
    Some(if has_rate { 1.0 / time / (1.0 + repeats(read, &base.skill)) } else { 0.0 })
}

impl Shown {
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
