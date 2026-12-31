use std::sync::Arc;

use redux_calc::{CalcOutput, CalcedBase};
use redux_core::{Game, SavedNumbers};
use redux_mods::{AilmentSteps, Buildup, BuildupSteps, DamagingAilment, DrainSteps, EvalContext, HitSteps, InherentBonus, KeywordFlags, ModFlags, ModParser, ModType, NoopBreakdown, RecordingBreakdown};
use rustc_hash::FxHashMap;

use crate::bridge::ailment_steps::Ailment;
use crate::derived::{derived, leech, status_numbers, statuses, Status};
use crate::leech::{Hands, Leech};
use crate::saved_numbers::saved_numbers;

/// Every calculated number the native engine can stand behind, under PoB's output names.
#[derive(Clone, Debug, Default)]
pub struct Outputs {
    pub player: ActorOutputs,
    pub minion: Option<ActorOutputs>,
}

#[derive(Clone, Debug, Default)]
pub struct ActorOutputs {
    pub(crate) own: FxHashMap<&'static str, f64>,
    /// Numbers that only the Calcs tab may show.
    pub(crate) withheld: Vec<(&'static str, f64)>,
    main_hand: FxHashMap<&'static str, f64>,
    off_hand: FxHashMap<&'static str, f64>,
    /// The state of the character once every buff and condition is settled.
    pub(crate) context: Option<EvalContext>,
    /// The same without what the main skill is or does.
    pub(crate) character_context: Option<EvalContext>,
    pub(crate) inherent: Vec<InherentBonus>,
    pub(crate) off_hand_context: Option<EvalContext>,
    pub(crate) off_hand_inherent: Vec<InherentBonus>,
    main_hit: Option<Box<HitSteps>>,
    off_hit: Option<Box<HitSteps>>,
    leech: Option<Leech>,
    /// What the main hand or the skill inflicts, then what the off hand does.
    statuses: [Vec<Status>; 2],
    drain: Option<Box<DrainSteps>>,
    buildup: Vec<(Buildup, BuildupSteps)>,
    main_ailments: Vec<(DamagingAilment, AilmentSteps)>,
    off_ailments: Vec<(DamagingAilment, AilmentSteps)>,
    has_hands: bool,
}

impl ActorOutputs {
    fn new(recorded: &RecordingBreakdown, is_attack: bool, names: &ModParser) -> Self {
        let mut out = Self {
            own: recorded.outputs.iter().copied().collect(),
            context: recorded.context.clone(),
            character_context: recorded.context.as_ref().map(|context| without_skill(context, names)),
            inherent: recorded.inherent.clone(),
            main_hit: recorded.hit_steps.clone(),
            off_hit: recorded.off_hand.as_ref().and_then(|off| off.hit_steps.clone()),
            drain: recorded.drain_steps.clone(),
            buildup: recorded.buildup_steps.clone(),
            main_ailments: recorded.ailment_steps.clone(),
            off_ailments: recorded.off_hand.as_ref().map(|off| off.ailment_steps.clone()).unwrap_or_default(),
            has_hands: is_attack,
            ..Self::default()
        };
        let hits = recorded.hit_outputs.iter().copied();
        if is_attack {
            out.main_hand = hits.clone().collect();
        }
        match &recorded.off_hand {
            Some(off) => {
                out.off_hand = off.hit_outputs.iter().copied().collect();
                out.off_hand_context.clone_from(&off.context);
                out.off_hand_inherent.clone_from(&off.inherent);
            }
            None => out.own.extend(hits),
        }
        out
    }

    /// The recording holds only the hits on an enemy that is not Heavy Stunned.
    fn forget_heavy_stun(&mut self) {
        self.buildup.retain(|(kind, _)| *kind != Buildup::HeavyStun);
        for name in ["HeavyStunBuildupAvg", "HitsToHeavyStun", "HeavyStunDuration", "TimeToHeavyStun", "HeavyStunUptime"] {
            self.own.remove(name);
        }
    }

    fn forget_hits(&mut self, recorded: &RecordingBreakdown) {
        (self.main_hit, self.off_hit) = (None, None);
        self.main_ailments.clear();
        self.off_ailments.clear();
        self.main_hand.clear();
        self.off_hand.clear();
        for (name, _) in &recorded.hit_outputs {
            self.own.remove(name);
        }
    }

    pub(crate) fn hit_steps(&self, hand: Option<&str>) -> Option<&HitSteps> {
        match hand {
            Some("MainHand") if self.has_hands => self.main_hit.as_deref(),
            Some("OffHand") => self.off_hit.as_deref(),
            None if !self.has_hands => self.main_hit.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn buildup_steps(&self, kind: Buildup) -> Option<&BuildupSteps> {
        self.buildup.iter().rev().find(|(own, _)| *own == kind).map(|(_, steps)| steps)
    }

    pub(crate) fn leech(&self) -> Option<&Leech> {
        self.leech.as_ref()
    }

    fn add_leech(&mut self, base: &CalcedBase, recorded: &RecordingBreakdown, names: &ModParser) {
        let Some(main) = recorded.leech_steps.as_deref().filter(|_| base.heavy_stun_uptime.is_none()) else { return };
        let holds = |name: &str| names.cond_id(name).zip(self.context.as_ref()).is_some_and(|(id, context)| context.condition(id));
        let off = match &recorded.off_hand {
            Some(off) => off.leech_steps.as_deref(),
            None => (self.has_hands && holds("HollowPalm")).then_some(main),
        };
        let hands = Hands { main, off, both_hit: base.skill.hits_with_both_weapons };
        let Some(leech) = leech(base, self, names, hands) else { return };
        let [main_hand, off_hand] = leech.of_hands();
        let has_mana = self.own.contains_key("Mana");
        self.own.extend(leech.numbers().into_iter().filter(|(name, _)| has_mana || !name.contains("Mana")));
        if self.has_hands {
            self.main_hand.extend(main_hand);
        }
        self.off_hand.extend(off_hand);
        self.leech = Some(leech);
    }

    fn add_statuses(&mut self, base: &CalcedBase, recorded: &RecordingBreakdown, names: &ModParser, crits_only: bool) {
        if base.heavy_stun_uptime.is_some() {
            return;
        }
        let hands = [recorded.leech_steps.as_deref(), recorded.off_hand.as_ref().and_then(|off| off.leech_steps.as_deref())];
        let found = statuses(base, self, names, hands, crits_only);
        let [main, off, total] = status_numbers(&found, recorded.off_hand.is_some());
        add_missing(&mut self.own, &total);
        if self.has_hands {
            self.main_hand.extend(main);
        }
        self.off_hand.extend(off);
        self.statuses = found;
    }

    pub(crate) fn status(&self, hand: Option<&str>, name: &str) -> Option<&Status> {
        let [main, off] = &self.statuses;
        let own = match hand {
            Some("MainHand") if self.has_hands => main,
            Some("OffHand") => off,
            None if !self.has_hands => main,
            _ => return None,
        };
        own.iter().find(|status| status.kind.name == name)
    }

    pub(crate) fn has_hands(&self) -> bool {
        self.has_hands
    }

    pub(crate) fn drain_steps(&self) -> Option<&DrainSteps> {
        self.drain.as_deref()
    }

    pub(crate) fn ailment_steps(&self, hand: Option<&str>, ailment: DamagingAilment) -> Option<&AilmentSteps> {
        let ailments = match hand {
            Some("MainHand") if self.has_hands => &self.main_ailments,
            Some("OffHand") => &self.off_ailments,
            None if !self.has_hands => &self.main_ailments,
            _ => return None,
        };
        ailments.iter().find(|(own, _)| *own == ailment).map(|(_, steps)| steps)
    }

    pub fn get(&self, name: &str) -> Option<f64> {
        let (values, name) = match name.split_once('.') {
            Some(("MainHand", name)) => (&self.main_hand, name),
            Some(("OffHand", name)) => (&self.off_hand, name),
            Some(_) => return None,
            None => (&self.own, name),
        };
        values.get(name).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (String, f64)> + '_ {
        let hands = [("", &self.own), ("MainHand.", &self.main_hand), ("OffHand.", &self.off_hand)];
        hands.into_iter().flat_map(|(hand, values)| values.iter().map(move |(name, value)| (format!("{hand}{name}"), *value)))
    }
}

fn without_skill(context: &EvalContext, names: &ModParser) -> EvalContext {
    let mut own = EvalContext { flags: ModFlags::empty(), keyword_flags: KeywordFlags::empty(), ..context.clone() };
    let named = names.conditions_starting_with("SkillName:").map(|(_, id)| id);
    for id in names.skill_type_conds.values().copied().chain(named) {
        if own.condition(id) {
            own.set_condition(id, false);
        }
    }
    own
}

/// What the configuration says about ailments.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chosen {
    pub chill: bool,
    pub only_crits: bool,
}

/// One calculated build, with everything the Calcs tab reads from it.
pub(crate) struct CalcedView {
    pub base: Arc<CalcedBase>,
    pub out: CalcOutput,
    pub outputs: Outputs,
    pub chosen: Chosen,
    /// What the minion's calculation recorded.
    pub minion: Option<Box<RecordingBreakdown>>,
}

impl CalcedView {
    /// The minion as the Calcs tab shows it, with everything that applies to it.
    pub(crate) fn minion(&self, names: &ModParser) -> Option<(CalcedBase, ActorOutputs)> {
        let recorded = self.minion.as_deref()?;
        let known = self.outputs.minion.as_ref()?;
        let mut base = self.base.minion.as_ref()?.base.clone();
        base.mod_db = recorded.modifiers.as_deref()?.clone();
        let mut minion = ActorOutputs::new(recorded, base.skill.is_attack, names);
        minion.own.extend(&known.own);
        add_missing(&mut minion.own, &saved_numbers(base.game, self.out.minion.as_deref()?, None).player);
        for name in FULL_DPS.iter().chain(WITHHELD_MINION) {
            minion.own.remove(name);
        }
        minion.forget_heavy_stun();
        minion.buildup.clear();
        let derived = derived(&base, &minion, names, false);
        add_missing(&mut minion.own, &derived);
        for name in WITHHELD_MINION.iter().chain(WITHHELD_MINION_VIEW) {
            minion.own.remove(name);
        }
        minion.own.extend([("CurrentChill", 0.0), ("CurrentShock", 0.0)]);
        minion.add_leech(&base, recorded, names);
        minion.add_statuses(&base, recorded, names, self.chosen.only_crits);
        let (player, context) = (self.base.mod_db.overlay(&[]), self.outputs.player.context.as_ref()?);
        let from_player = |status: &Status| {
            let name = format!("Enemy:Self{}Chance", status.kind.name);
            names.resolve_pob_stat(&name, None).iter().any(|&stat| player.sum(ModType::Base, stat, context, &mut NoopBreakdown) != 0.0)
        };
        minion.statuses.iter_mut().for_each(|hand| hand.retain(|status| !from_player(status)));
        Some((base, minion))
    }
}

const FULL_DPS: &[&str] = &["FullDPS", "FullDotDPS"];

/// PoB leaves lucky block rolls out of this number, so the engine's own differs.
const WITHHELD_POE2: &[&str] = &["EffectiveSpellBlockChance"];
/// PoB counts a chill from the configuration in an order the engine does not follow.
const WITHHELD_IF_CHILLED: &[&str] = &["EHPSurvivalTime", "enemySkillTime", "CurrentChill"];
const WITHHELD_MINION: &[&str] = &["EHPSurvivalTime", "MaximumRage"];
/// PoB counts these another way for a minion than for the player.
const WITHHELD_MINION_VIEW: &[&str] =
    &["enemySkillTime", "Mana", "ManaUnreserved", "ManaRegenRecovery", "NetManaRegen", "SelfStunChance", "StunAvoidChance", "StunDuration", "BlockDuration"];

fn add_missing(own: &mut FxHashMap<&'static str, f64>, saved: &[(&'static str, f64)]) {
    for &(name, value) in saved {
        own.entry(name).or_insert(value);
    }
}

impl Outputs {
    pub(crate) fn add_full_dps(&mut self, saved: &SavedNumbers) {
        let full = saved.player.iter().filter(|(name, _)| FULL_DPS.contains(name));
        self.player.own.extend(full.copied());
    }

    pub(crate) fn new(
        base: &CalcedBase,
        out: &CalcOutput,
        saved: &SavedNumbers,
        recorded: &RecordingBreakdown,
        names: &ModParser,
        has_darkness_gem: bool,
        chosen: Chosen,
    ) -> Self {
        let mut player = ActorOutputs::new(recorded, base.skill.is_attack, names);
        if let (Some(own), Some(empowered)) = (&mut player.character_context, base.empowered) {
            own.set_condition(empowered, base.ctx.condition(empowered));
        }
        if base.heavy_stun_uptime.is_some() {
            player.forget_hits(recorded);
        }
        if names.cond_id("EnemyDazed").is_some_and(|dazed| base.ctx.condition(dazed)) {
            player.forget_heavy_stun();
        }
        add_missing(&mut player.own, &saved.player);
        for name in FULL_DPS {
            player.own.remove(name);
        }
        let withheld = match base.game {
            Game::Poe2 => WITHHELD_POE2,
            Game::Poe1 if chosen.chill => WITHHELD_IF_CHILLED,
            Game::Poe1 => &[],
        };
        for name in withheld {
            player.withheld.extend(player.own.remove(name).map(|own| (*name, own)));
        }
        let ailments: Vec<_> = [&player.off_ailments, &player.main_ailments]
            .into_iter()
            .flatten()
            .filter_map(|(ailment, steps)| Ailment::new(base.game, *ailment, steps))
            .flat_map(|ailment| ailment.numbers())
            .collect();
        add_missing(&mut player.own, &ailments);
        let derived = derived(base, &player, names, has_darkness_gem);
        add_missing(&mut player.own, &derived);
        player.add_leech(base, recorded, names);
        player.add_statuses(base, recorded, names, chosen.only_crits);
        let minion = recorded.minion.as_deref().filter(|_| out.minion.is_some()).map(|recorded| {
            let mut minion = ActorOutputs::new(recorded, false, names);
            add_missing(&mut minion.own, &saved.minion);
            if let Some(own) = base.minion.as_deref() {
                minion.add_leech(&own.base, recorded, names);
                // PoB lowers what some minions leech by a share that is not known here.
                if minion.own.iter().any(|(name, value)| name.contains("LeechGain") && *value != 0.0) {
                    minion.own.retain(|name, _| !name.contains("Leech"));
                    minion.leech = None;
                }
            }
            for name in WITHHELD_MINION {
                minion.own.remove(name);
            }
            minion
        });
        Self { player, minion }
    }
}
