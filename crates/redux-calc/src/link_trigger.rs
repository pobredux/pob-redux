use redux_core::{Build, Game, Gem, SocketGroup};
use redux_data::{GrantedEffectDef, SkillDatabase};
use redux_mods::store::TRIGGER_BONUS_SOURCE;
use redux_mods::{EvalContext, ModDb, ModFlags, ModType, Modifier, NoopBreakdown, StatId};

use crate::env::CalcedBase;
use crate::gear_state::Hands;
use crate::gem_level::GemRanker;
use crate::meta_trigger::with_main_skill;
use crate::pipeline::{calculate, SERVER_TICK_RATE};
use crate::skill_eval::{
    active_candidates, config_choice, config_number, is_swapped_out, setting_skips_cooldown, ActiveCandidate, CryTrigger,
    ExertingWarcry,
};
use crate::skill_scope::{SkillScope, SupportGem};

const SERVER_TICK: f64 = 0.033;
const SIMULATED_USES: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum LinkKind {
    Channelling { interval: f64 },
    AttackCrit { chance: f64 },
    AttackHit,
    LinkedMelee,
    Exerted(CryTrigger),
    Event(EventRule),
    OnBlock,
    Focus { every: f64 },
    WandAttack,
    BowAttackMana { cost_multiple: f64 },
    Movement,
    AnySkill,
    AnyHit,
    Hex { overlaps: Option<f64> },
    Brand,
    Snipe,
    QueensDemand,
    CooldownOnly,
    OnDeath,
    Allied { rate: f64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Place {
    #[default]
    Anywhere,
    SameGroup,
    OtherGroup,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct EventRule {
    any_type: &'static [&'static str],
    also: Option<&'static str>,
    weapon: ModFlags,
    place: Place,
    on_use: bool,
    on_crit: bool,
    once_per_use: bool,
    rotates: bool,
    chance: f64,
    least_mana: f64,
    least_life: f64,
}

impl EventRule {
    const fn any(any_type: &'static [&'static str]) -> Self {
        Self {
            any_type,
            also: None,
            weapon: ModFlags::empty(),
            place: Place::Anywhere,
            on_use: false,
            on_crit: false,
            once_per_use: false,
            rotates: false,
            chance: 100.0,
            least_mana: 0.0,
            least_life: 0.0,
        }
    }

    const fn linked(any_type: &'static [&'static str]) -> Self {
        Self { place: Place::SameGroup, ..Self::any(any_type) }
    }

    const fn rotating(any_type: &'static [&'static str]) -> Self {
        Self { rotates: true, ..Self::any(any_type) }
    }
}

const JUDGEMENTS: [&str; 2] = ["AtziriUniqueStaffFlameblast", "AtziriUniqueStaffStormCall"];
const DEALS_DAMAGE: &[&str] = &["Damage", "Attack"];

fn event_of_skill(id: &str, ctx: &EvalContext, conds: &redux_mods::WellKnownConds) -> Option<EventRule> {
    Some(match id {
        "TriggeredSupportBonespire" => EventRule::linked(&["Warcry"]),
        "TriggeredSupportFissure" => EventRule { on_use: true, ..EventRule::linked(&["Slam"]) },
        "TriggeredSupportPyre" if ctx.condition(conds.enemy_ignited) => EventRule { chance: 50.0, ..EventRule::linked(&["Melee"]) },
        "PrismaticBurst" => EventRule::linked(&["Attack"]),
        "TriggeredSupportVoidstorm" => EventRule { also: Some("Rain"), on_use: true, ..EventRule::linked(&["Attack"]) },
        "TriggeredSupportCrystalfall" => EventRule::linked(&["Melee"]),
        "TriggeredSupportKineticInstability" | "TriggeredSupportGreaterKineticInstability" => {
            EventRule { rotates: true, ..EventRule::linked(&["Attack"]) }
        }
        "TriggeredMoonfall" => EventRule { on_crit: true, once_per_use: true, ..EventRule::rotating(&["Melee"]) },
        _ => return None,
    })
}

fn event_of_support(id: &str, build: &Build, slot: Option<&str>, killed_recently: bool) -> Option<EventRule> {
    let on_kill = |rule: EventRule| killed_recently.then_some(EventRule { also: Some("Melee"), ..rule });
    Some(match id {
        "SupportUniqueMjolnerLightningSpellsCastOnHit" => EventRule {
            weapon: ModFlags::MACE.union(ModFlags::ONE_HAND),
            place: Place::OtherGroup,
            ..EventRule::rotating(DEALS_DAMAGE)
        },
        "SupportTriggerSpellOnBowAttackFreezeHit" => {
            EventRule { weapon: ModFlags::BOW, place: Place::OtherGroup, ..EventRule::rotating(DEALS_DAMAGE) }
        }
        "SupportUniqueCosprisMaliceColdSpellsCastOnMeleeCriticalStrike" => {
            EventRule { weapon: ModFlags::SWORD.union(ModFlags::ONE_HAND), on_crit: true, ..EventRule::rotating(&["Melee"]) }
        }
        "SupportTriggerSpellOnUnarmedMeleeCriticalHit" => {
            EventRule { weapon: ModFlags::UNARMED, on_crit: true, ..EventRule::rotating(&["Melee"]) }
        }
        "SupportTriggerSpellOnKill" => on_kill(EventRule::rotating(&["Attack"]))?,
        "SupportCastOnMeleeKillTriggered" => {
            on_kill(EventRule { place: Place::SameGroup, ..EventRule::rotating(&["Attack"]) })?
        }
        "SupportTriggerSpellOnAttack" => EventRule { weapon: ModFlags::WAND, on_use: true, ..EventRule::rotating(DEALS_DAMAGE) },
        "SupportTriggerSpellOnBowAttack" => EventRule { weapon: ModFlags::BOW, on_use: true, ..EventRule::rotating(DEALS_DAMAGE) },
        "SupportTriggerBowSkillOnBowAttack" if worn_line(build, slot, "when you cast a spell while wielding a bow").is_some() => {
            EventRule { on_use: true, ..EventRule::rotating(&["Spell"]) }
        }
        "SupportTriggerBowSkillOnBowAttack" => {
            EventRule { weapon: ModFlags::BOW, on_use: true, ..EventRule::rotating(&["Attack"]) }
        }
        "SupportTriggerFireSpellOnHit" => EventRule::rotating(&["Melee"]),
        "SupportCurseOnTrapTriggered" => EventRule::rotating(&["Trapped"]),
        "SupportCastOnManaSpent" => {
            let (chance, least_mana) = spending_terms(build, slot, "mana");
            EventRule { chance, least_mana, once_per_use: true, ..EventRule::any(&[]) }
        }
        "SupportCastOnLifeSpent" => {
            let (chance, least_life) = spending_terms(build, slot, "life");
            EventRule { chance, least_life, once_per_use: true, ..EventRule::any(&[]) }
        }
        _ => return None,
    })
}

fn event_of_item(group: &SocketGroup, build: &Build, eff: &GrantedEffectDef) -> Option<(LinkKind, Option<f64>)> {
    let source = group.source.as_deref()?.strip_prefix("Item:")?.split_once(':')?.1;
    let title = source.rsplit_once(',')?.0.to_ascii_lowercase();
    let any_attack = EventRule::any(&["Melee", "Attack"]);
    let any_hit = EventRule::any(DEALS_DAMAGE);
    let (rule, cooldown) = match title.as_str() {
        "shroud of the lightless" | "replica eternity shroud" => return Some((LinkKind::CooldownOnly, None)),
        "law of the wilds" => (EventRule { weapon: ModFlags::CLAW, ..any_attack }, None),
        "the rippling thoughts" if eff.name == "Storm Cascade" => (any_attack, None),
        "the surging thoughts" if eff.name == "Storm Cascade" => (EventRule { on_use: true, ..any_attack }, None),
        "limbsplit" | "the cauteriser" | "ngamahu's flame" | "starcaller" | "replica gifts from above" => (any_attack, None),
        "moonbender's wing" => (any_attack, Some(1.0)),
        "lioneye's paws" | "replica lioneye's paws" => {
            (EventRule { weapon: ModFlags::BOW, on_use: true, ..EventRule::any(&["Attack"]) }, Some(1.0))
        }
        "duskblight" | "cameria's avarice" | "uul-netol's embrace" | "rigwald's crest" | "jorrhast's blacksteel" | "ashcaller"
        | "arakaali's fang" | "sporeguard" | "mark of the elder" | "mark of the shaper" => (any_hit, None),
        _ => return None,
    };
    let line = worn_line(build, group.slot.as_deref(), &format!(" {}", eff.name.to_ascii_lowercase()));
    let chance = line.and_then(|line| line.split_once("% chance to trigger ")?.0.parse::<f64>().ok());
    Some((LinkKind::Event(EventRule { chance: chance.unwrap_or(100.0), ..rule }), cooldown))
}

fn worn_line(build: &Build, slot: Option<&str>, part: &str) -> Option<String> {
    let worn = build.equipped_items();
    let (_, item) = worn.iter().find(|(name, _)| slot.is_some_and(|slot| name.eq_ignore_ascii_case(slot)))?;
    item.all_mod_lines().map(|line| line.text.to_ascii_lowercase()).find(|line| line.contains(part))
}

fn spending_terms(build: &Build, slot: Option<&str>, pool: &str) -> (f64, f64) {
    let line = worn_line(build, slot, "socketed spells when you spend at least").filter(|line| line.contains(pool));
    let line = line.unwrap_or_default();
    let mut numbers = line.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse::<f64>().ok());
    (numbers.next().unwrap_or(0.0), numbers.next().unwrap_or(0.0))
}

const SNIPE_SUPPORT: &str = "ChannelledSnipeSupport";

pub(crate) struct SnipeUse {
    pub stages: f64,
    pub hit_more: f64,
    pub ailment_more: f64,
    pub is_snipe: bool,
    pub only_triggers: bool,
}

impl SnipeUse {
    pub(crate) fn resolve<'a>(
        ranker: &GemRanker<'a>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, group, .. } = *ranker;
        if build.game != Game::Poe1 {
            return None;
        }
        let snipe_support = |ranker: &GemRanker<'a>, gem: &Gem, eff: &GrantedEffectDef| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
            scope.supports.iter().find(|sup| sup.eff.id == SNIPE_SUPPORT).map(|sup| {
                skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level).0
            })
        };
        let is_snipe = eff.name == "Snipe";
        let stats = match is_snipe {
            true => {
                let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
                skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level).0
            }
            false => snipe_support(ranker, gem, eff)?,
        };
        let groups = &build.active_skill_set_ref()?.groups;
        let (mut most, mut triggered) = (0.0f64, Vec::new());
        for group_near in groups.iter().filter(|other| other.enabled) {
            let near = GemRanker { group: group_near, ..*ranker };
            for candidate in &active_candidates(build, skills, group_near).0 {
                if candidate.eff.name == "Snipe" {
                    let rank = near.supported_rank(candidate.gem, candidate.eff, ctx, mod_db);
                    let (stats, _) = skills.eval_skill_stats(build.game, candidate.eff, rank.level, rank.quality, build.level);
                    most = most.max(stats.get("snipe_max_stacks").copied().unwrap_or(0.0));
                } else if group_near.slot == group.slot && snipe_support(&near, candidate.gem, candidate.eff).is_some() {
                    triggered.push(candidate.eff.id.as_str());
                }
            }
        }
        let stages = config_number(build, "configSnipeStages").unwrap_or(0.0).min(most);
        let position = triggered.iter().position(|id| *id == eff.id);
        if !is_snipe && position.is_none_or(|at| at as f64 >= stages) {
            return None;
        }
        let only_triggers = is_snipe && !triggered.is_empty();
        let more = |name: &str| if only_triggers { 0.0 } else { stats.get(name).copied().unwrap_or(0.0) * stages };
        Some(Self {
            stages,
            hit_more: more("snipe_triggered_skill_hit_damage_+%_final_per_stage"),
            ailment_more: more("snipe_triggered_skill_ailment_damage_+%_final_per_stage"),
            is_snipe,
            only_triggers,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkTrigger {
    kind: LinkKind,
    support: Option<String>,
    support_from_item: bool,
    rotates: bool,
    slot: Option<String>,
    group: usize,
    trigger_cooldown: f64,
    added_cast: AddedCastTime,
    own_cooldown: f64,
    recovery: f64,
    fixed_cooldown: Option<f64>,
    ignores_ticks: bool,
    rotation: Vec<f64>,
    position: usize,
    rate_mult: f64,
    repeat_count: StatId,
    curse_cooldown: Option<f64>,
}

fn by_link(eff: &GrantedEffectDef, id: &str) -> bool {
    eff.id.replacen("Awakened", "", 1) == id
}

fn trigger_support<'s, 'a>(scope: &'s SkillScope<'a>) -> Option<&'s SupportGem<'a>> {
    scope.supports.iter().find(|sup| sup.eff.add_skill_types.iter().any(|ty| ty == "Triggered"))
}

fn up_to_tick(time: f64) -> f64 {
    (time * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE
}

// Follows PoB's loop step by step, float drift included, so the counts agree.
fn rotation_rate(cooldowns: &[f64], position: usize, source_rate: f64, chance: f64) -> f64 {
    let step = 1.0 / source_rate;
    let end = step * SIMULATED_USES;
    let mut ready_at = vec![0.0; cooldowns.len()];
    let mut used = vec![0.0; cooldowns.len()];
    let (mut turn, mut now) = (0, 0.0);
    while now < end {
        for offset in 0..cooldowns.len() {
            let skill = (turn + offset) % cooldowns.len();
            if ready_at[skill] <= now {
                used[skill] += 1.0;
                let ready = SERVER_TICK * (now / SERVER_TICK).floor() + cooldowns[skill];
                ready_at[skill] = SERVER_TICK * (ready / SERVER_TICK).ceil();
                break;
            }
        }
        turn = (turn + 1) % cooldowns.len();
        now += step;
    }
    let waited = step / chance.max(1e-9) * 100.0 - step;
    match used.get(position) {
        Some(&count) if count > 0.0 => 1.0 / (end / count + waited),
        _ => 0.0,
    }
}

pub(crate) fn saviour_reflection(
    build: &Build,
    skills: &SkillDatabase,
    compile: impl Fn(&Build) -> Option<CalcedBase>,
) -> Option<CalcedBase> {
    const LESS_DAMAGE: f64 = -50.0;
    const MIRAGES: f64 = 2.0;
    let weapon_set = build.active_weapon_set();
    let groups = &build.active_skill_set_ref()?.groups;
    let sword = ModFlags::SWORD | ModFlags::ONE_HAND;
    let mut best: Option<(f64, CalcedBase)> = None;
    for (index, group) in groups.iter().enumerate().filter(|(_, group)| group.enabled) {
        if group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, weapon_set)) {
            continue;
        }
        for (active, candidate) in active_candidates(build, skills, group).0.iter().enumerate() {
            if !candidate.eff.is_attack() {
                continue;
            }
            let Some(compiled) = compile(&with_main_skill(build, index, active, weapon_set)) else { continue };
            if !compiled.skill.flags.contains(sword) || compiled.skill.flags.contains(ModFlags::TOTEM) {
                continue;
            }
            let out = calculate(&compiled, &[], &mut NoopBreakdown);
            if out.crit_chance > 0.0 && best.as_ref().is_none_or(|(dps, _)| out.hit_dps > *dps) {
                best = Some((out.hit_dps, compiled));
            }
        }
    }
    let (_, mut reflection) = best?;
    let items = build.equipped_items();
    let worn = |slot: &str| items.iter().find(|(place, _)| *place == slot).map(|(_, item)| &item.name);
    let shared = worn("Weapon 1").is_some_and(|name| Some(name) == worn("Weapon 2"));
    reflection.mod_db.add(Modifier::new(reflection.stats.damage, ModType::More, LESS_DAMAGE).with_source(TRIGGER_BONUS_SOURCE));
    reflection.skill.has_cost = false;
    reflection.skill.dps_multiplier *= if shared { MIRAGES / 2.0 } else { MIRAGES };
    Some(reflection)
}

impl LinkTrigger {
    pub(crate) fn by_attack_hits(group: usize, cooldown: f64, recovery: f64, repeat_count: StatId) -> Self {
        Self {
            kind: LinkKind::AttackHit,
            support: None,
            support_from_item: false,
            rotates: false,
            slot: None,
            group,
            trigger_cooldown: 0.0,
            added_cast: AddedCastTime::default(),
            own_cooldown: cooldown,
            recovery,
            fixed_cooldown: None,
            ignores_ticks: false,
            rotation: vec![cooldown / recovery],
            position: 0,
            rate_mult: 1.0,
            repeat_count,
            curse_cooldown: None,
        }
    }

    pub(crate) fn resolve<'a>(
        ranker: &GemRanker<'a>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        hands: Option<&Hands>,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Option<Self> {
        let GemRanker { build, skills, parser, group, .. } = *ranker;
        if build.game != Game::Poe1 {
            return None;
        }
        let s = parser.stats;
        let scope_of = |ranker: &GemRanker<'a>, gem: &Gem, eff: &GrantedEffectDef| {
            let rank = ranker.supported_rank(gem, eff, ctx, mod_db);
            let scope = SkillScope::new(ranker, gem, eff, rank, ctx, mod_db);
            (rank, scope)
        };
        let (rank, scope) = scope_of(ranker, gem, eff);
        let (_, row) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
        let sup = trigger_support(&scope);
        let is = |id: &str| sup.is_some_and(|sup| by_link(sup.eff, id));
        let sup_row = sup.map(|sup| skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level));
        let sup_stat = |name: &str| sup_row.as_ref().and_then(|(stats, _)| stats.get(name)).copied();
        let groups = &build.active_skill_set_ref()?.groups;
        let same_slot = |other: &SocketGroup| other.enabled && other.slot == group.slot;
        let killed_recently = ctx.condition(parser.conds.killed_recently);
        let from_tree = || (eff.id == "TriggeredMoltenStrike").then_some((LinkKind::Event(EventRule::any(&["Melee", "Attack"])), None));
        let item_event = event_of_item(group, build, eff).or_else(from_tree);
        let kind = match eff.id.as_str() {
            "DoomBlast" => LinkKind::Hex {
                overlaps: config_number(build, "curseOverlaps").filter(|overlaps| *overlaps > 0.0),
            },
            "TempestShield" => LinkKind::CooldownOnly,
            "SupportBluntWeaponShockwave" | "TriggeredSupportVoidShockwave" => LinkKind::LinkedMelee,
            "RaiseSpiders" => LinkKind::AnyHit,
            id if JUDGEMENTS.contains(&id) => LinkKind::QueensDemand,
            "Combust" => LinkKind::Exerted(CryTrigger::Combust),
            id if event_of_skill(id, ctx, &parser.conds).is_some() => {
                LinkKind::Event(event_of_skill(id, ctx, &parser.conds)?)
            }
            _ if is("BattlemagesCrySupport") => LinkKind::Exerted(CryTrigger::SupportedSpell),
            _ if is("SupportTriggerElementalSpellOnBlock") || is("SupportUniqueVirulenceSpellsCastOnBlock") => LinkKind::OnBlock,
            _ if is("SupportTriggerSpellFromHelmet") => {
                let focus = skills.effects.get("Focus")?;
                let duration = focus.constant_stats.iter().find(|(stat, _)| stat == "base_skill_effect_duration")?.1;
                let faster = scope.effect(mod_db, &[parser.extra_stat("FocusCooldownRecovery")]).max(0.05);
                LinkKind::Focus { every: duration / 1000.0 + focus.levels.get(&1)?.cooldown? / faster }
            }
            _ if is("SupportCastWhileChannellingTriggered") => {
                let interval = groups.iter().filter(|g| same_slot(g)).find_map(|group| {
                    let ranker = GemRanker { group, ..*ranker };
                    let (actives, _) = active_candidates(build, skills, group);
                    actives.iter().filter(|c| c.eff.has_skill_type("Channel")).find_map(|c| {
                        let (_, scope) = scope_of(&ranker, c.gem, c.eff);
                        let linked = scope.supports.iter().map(|sup| sup.eff);
                        if trigger_support(&scope).is_some() || hands.is_some_and(|hands| !hands.can_use(build.game, c.eff, linked)) {
                            return None;
                        }
                        scope.supports.iter().find_map(|sup| {
                            let (stats, _) =
                                skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level);
                            stats.get("cast_while_channelling_time_ms").map(|ms| ms / 1000.0)
                        })
                    })
                })?;
                LinkKind::Channelling { interval }
            }
            _ if is("SupportCastOnCritTriggered") => {
                let linked = groups.iter().filter(|g| same_slot(g)).flat_map(|group| &group.gems);
                let chance = linked.filter(|gem| gem.enabled).find_map(|gem| {
                    let own = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
                    skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &own.id).chain([own]).find_map(|eff| {
                        let rank = ranker.rank(gem, eff, ctx, mod_db);
                        let (stats, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
                        stats.get("cast_linked_spells_on_attack_crit_%").copied()
                    })
                });
                LinkKind::AttackCrit { chance: chance.unwrap_or(100.0) }
            }
            _ if sup.is_some_and(|sup| event_of_support(&sup.eff.id, build, group.slot.as_deref(), killed_recently).is_some()) => {
                LinkKind::Event(event_of_support(&sup?.eff.id, build, group.slot.as_deref(), killed_recently)?)
            }
            _ if is("SupportMarkOnHit") => LinkKind::AttackHit,
            _ if is("SupportSpellslinger") => LinkKind::WandAttack,
            _ if is("SupportUniqueSuspendInTimeCanUse") => LinkKind::Movement,
            _ if is("SupportTriggerSpellOnSkillUse") => LinkKind::AnySkill,
            _ if is("SupportManaforgedArrows") => LinkKind::BowAttackMana {
                cost_multiple: sup_stat("support_manaforged_arrows_mana_cost_%_threshold").unwrap_or(0.0) / 100.0,
            },
            _ if ["SupportCastWhenStunned", "SupportCastOnDamageTaken", "SupportCastWhenDamageTaken", "SupportCastOnWardBreak"]
                .iter()
                .any(|id| is(id)) =>
            {
                LinkKind::CooldownOnly
            }
            _ if is("SupportCastOnDeath") => LinkKind::OnDeath,
            _ if is("SupportAutomation") || is("SupportAutoexertion") => LinkKind::CooldownOnly,
            _ if is("SupportIntuitiveLink") => LinkKind::Allied { rate: config_number(build, "linkedSourceRate").unwrap_or(0.0) },
            _ if is("SupportBrandSupport") => LinkKind::Brand,
            _ if is(SNIPE_SUPPORT) && SnipeUse::resolve(ranker, gem, eff, ctx, mod_db).is_some() => LinkKind::Snipe,
            _ => item_event?.0,
        };
        let added_cast = |scope: &SkillScope<'_>, eff: &GrantedEffectDef| AddedCastTime {
            time: if scope.flag(mod_db, s.cast_time_adds_cooldown) { eff.cast_time } else { 0.0 },
            speed_inc: scope.sum(mod_db, ModType::Inc, s.speed),
            speed_more: scope.more(mod_db, s.speed),
        };
        let added_cast_time = |scope: &SkillScope<'_>, eff: &GrantedEffectDef| added_cast(scope, eff).seconds(0.0);
        let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
        let row_cooldown = row.as_ref().and_then(|row| row.cooldown).unwrap_or(0.0);
        let row_cooldown = item_event.filter(|(event, _)| *event == kind).and_then(|(_, own)| own).unwrap_or(row_cooldown);
        let fixed = |scope: &SkillScope<'_>, eff: &GrantedEffectDef| {
            let skipped = setting_skips_cooldown(build, &eff.id).unwrap_or(false);
            scope.fixed(mod_db, s.cooldown_recovery).or(skipped.then_some(0.0))
        };
        let active_part = [("SupportAutomation", "Automation"), ("SupportAutoexertion", "Autoexertion")];
        let trigger_base = if let Some((_, active)) = active_part.iter().find(|(id, _)| is(id)) {
            skills.effects.get(*active).and_then(|own| own.levels.get(&1)?.cooldown)
        } else {
            sup_row.as_ref().and_then(|(_, row)| row.as_ref()?.cooldown)
        };
        let shared = match kind {
            LinkKind::Channelling { .. } | LinkKind::Brand => 0.0,
            _ => trigger_base.unwrap_or(row_cooldown),
        };
        let cycle = |scope: &SkillScope<'_>, own: f64, eff: &GrantedEffectDef| {
            let recovery = scope.effect(mod_db, &[s.cooldown_recovery]).max(0.05);
            let added = scope.sum(mod_db, ModType::Base, s.cooldown_recovery);
            let trigger = (shared + added_cast_time(scope, eff)) / recovery;
            fixed(scope, eff).unwrap_or((own + added) / recovery).max(trigger)
        };
        let rotates = match kind {
            LinkKind::Channelling { .. } | LinkKind::AttackCrit { .. } | LinkKind::Movement | LinkKind::Brand => true,
            LinkKind::OnBlock | LinkKind::Allied { .. } | LinkKind::Exerted(CryTrigger::SupportedSpell) => true,
            LinkKind::Event(rule) => rule.rotates,
            _ => false,
        };
        let support = sup.filter(|_| rotates).map(|sup| sup.eff.id.clone());
        let (mut rotation, mut position) = (Vec::new(), 0);
        if let Some(id) = &support {
            for other in groups.iter().filter(|g| same_slot(g)) {
                let ranker = GemRanker { group: other, ..*ranker };
                let is_own = std::ptr::eq(other, group) || (other.gems.len(), &other.slot) == (group.gems.len(), &group.slot);
                if kind == LinkKind::OnBlock && !is_own {
                    continue;
                }
                let (actives, _) = active_candidates(build, skills, other);
                for c in &actives {
                    let (rank, scope) = scope_of(&ranker, c.gem, c.eff);
                    if trigger_support(&scope).is_none_or(|own| own.eff.id != *id && kind != LinkKind::OnBlock) {
                        continue;
                    }
                    if is_own && c.eff.id == eff.id {
                        position = rotation.len();
                    }
                    let (_, row) = skills.eval_skill_stats(build.game, c.eff, rank.level, rank.quality, build.level);
                    rotation.push(cycle(&scope, row.and_then(|row| row.cooldown).unwrap_or(0.0), c.eff));
                }
            }
        }
        if kind == LinkKind::QueensDemand {
            for other in groups.iter().filter(|g| same_slot(g)) {
                let ranker = GemRanker { group: other, ..*ranker };
                let (actives, _) = active_candidates(build, skills, other);
                for c in actives.iter().filter(|c| JUDGEMENTS.contains(&c.eff.id.as_str())) {
                    if c.eff.id == eff.id {
                        position = rotation.len();
                    }
                    let (rank, scope) = scope_of(&ranker, c.gem, c.eff);
                    let (_, row) = skills.eval_skill_stats(build.game, c.eff, rank.level, rank.quality, build.level);
                    rotation.push(cycle(&scope, row.and_then(|row| row.cooldown).unwrap_or(0.0), c.eff));
                }
            }
        }
        if rotation.is_empty() {
            rotation.push(cycle(&scope, row_cooldown, eff));
        }
        let stored = row
            .as_ref()
            .and_then(|row| row.stored_uses)
            .or_else(|| sup_row.as_ref().and_then(|(_, row)| row.as_ref()?.stored_uses))
            .unwrap_or(0.0);
        let bots = eff.is_spell() && mod_db.overlay(&[]).flag(s.have_trigger_bots, ctx);
        Some(Self {
            kind,
            support,
            support_from_item: sup.is_some_and(|sup| sup.eff.from_item),
            rotates,
            slot: group.slot.clone(),
            group: build.main_group_index(),
            trigger_cooldown: trigger_base.unwrap_or(0.0),
            added_cast: added_cast(&scope, eff),
            own_cooldown: row_cooldown + scope.sum(mod_db, ModType::Base, s.cooldown_recovery),
            recovery,
            fixed_cooldown: fixed(&scope, eff),
            ignores_ticks: matches!(kind, LinkKind::Hex { .. }) || stored > 1.0 || is("SupportAutoexertion"),
            rotation,
            position,
            rate_mult: if bots { 2.0 } else { 1.0 },
            repeat_count: s.repeat_count,
            curse_cooldown: (eff.id == "DoomBlast" && config_choice(build, "doomBlastSource").is_none_or(|by| by == "vixen"))
                .then(|| skills.effects.get("SupportUniqueCastCurseOnCurse")?.levels.get(&1)?.cooldown)
                .flatten()
                .map(|cooldown| cooldown / recovery / recovery),
        })
    }

    pub(crate) fn on_death(&self) -> bool {
        self.kind == LinkKind::OnDeath
    }

    pub(crate) fn own_interval(&self) -> f64 {
        let own = self.fixed_cooldown.unwrap_or(self.own_cooldown / self.recovery);
        if self.ignores_ticks { own } else { up_to_tick(own) }
    }

    // None means PoB finds nothing that sets the trigger off and treats the skill as cast by hand.
    pub(crate) fn rate(
        &self,
        base: &CalcedBase,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
    ) -> Option<f64> {
        let cast_time = if self.added_cast.time > 0.0 {
            self.added_cast.seconds(calculate(base, &[], &mut NoopBreakdown).buffed_cast_speed)
        } else {
            0.0
        };
        let settle = |time: f64, exact: bool| if exact { time } else { up_to_tick(time) };
        let cooldown = self.fixed_cooldown.map_or_else(
            || {
                let own = settle(self.own_cooldown / self.recovery, self.ignores_ticks);
                let trigger = settle((self.trigger_cooldown + cast_time) / self.recovery, self.kind == LinkKind::Brand);
                own.max(trigger)
            },
            up_to_tick,
        );
        let cap = if cooldown > 0.0 { 1.0 / cooldown } else { f64::INFINITY };
        let simulate = |rate: f64, chance: f64| rotation_rate(&self.rotation, self.position, rate, chance) * self.rate_mult;
        match self.kind {
            // PoB takes one death every 60,000 seconds.
            LinkKind::OnDeath => return Some(self.recovery / 60_000.0),
            LinkKind::CooldownOnly => return cap.is_finite().then_some(cap),
            LinkKind::OnBlock => return cap.is_finite().then(|| simulate(cap, 100.0)),
            LinkKind::Focus { every } => return Some(1.0 / every),
            LinkKind::Allied { rate } => return Some(if rate > 0.0 { simulate(rate, 100.0) } else { 0.0 }),
            LinkKind::Channelling { interval } => return Some(simulate(1.0 / interval, 100.0)),
            _ => {}
        }
        let source = self.best_source(build, skills, compile)?;
        let mut rate = source.rate * source.unleashed;
        let mut chance = 100.0;
        if let LinkKind::Exerted(_) = self.kind {
            let cry = source.cry?;
            // Dividing by the tick length pushes an exact multiple up one tick, as PoB does.
            let wait = SERVER_TICK * (cry.cooldown / SERVER_TICK).ceil();
            rate = (rate * cry.duration).min(cry.exerts) / (cry.cast_time / source.action_speed + wait);
        }
        if let LinkKind::BowAttackMana { cost_multiple } = self.kind {
            let cost = calculate(base, &[], &mut NoopBreakdown).unrounded_mana_cost;
            if cost > 0.0 {
                if source.unrounded_mana_cost <= 0.0 {
                    return Some(0.0);
                }
                rate /= (cost * cost_multiple / source.unrounded_mana_cost).ceil();
            }
        }
        if source.is_attack && self.counts_hits() {
            chance *= source.hit_chance / 100.0;
            if let LinkKind::AttackCrit { chance: on_crit } = self.kind {
                chance *= source.crit_chance / 100.0 * on_crit / 100.0;
            }
            if matches!(self.kind, LinkKind::Event(rule) if rule.on_crit) {
                chance *= source.crit_chance / 100.0;
            }
        }
        if let LinkKind::Event(rule) = self.kind {
            chance *= rule.chance / 100.0;
            if rule.once_per_use {
                rate /= source.repeats;
            }
        }
        if rate <= 0.0 {
            return Some(0.0);
        }
        if self.ignores_ticks && !self.rotates {
            if let Some(cooldown) = self.curse_cooldown {
                rate = rotation_rate(&[cooldown], 0, rate, 100.0);
            }
            let overlaps = if let LinkKind::Hex { overlaps } = self.kind { overlaps.unwrap_or(1.0) } else { 1.0 };
            return Some((rate * overlaps).min(cap));
        }
        Some(simulate(rate, chance))
    }

    fn best_source(
        &self,
        build: &Build,
        skills: &SkillDatabase,
        compile: impl Fn(&Build) -> Option<CalcedBase>,
    ) -> Option<TriggerSource> {
        let weapon_set = build.active_weapon_set();
        let groups = &build.active_skill_set_ref()?.groups;
        let mut best: Option<TriggerSource> = None;
        for (index, group) in groups.iter().enumerate().filter(|(_, group)| group.enabled) {
            let linked = matches!(self.kind, LinkKind::AttackCrit { .. } | LinkKind::LinkedMelee | LinkKind::Hex { .. } | LinkKind::Brand | LinkKind::Snipe
            );
            let swapped_out = group.slot.as_deref().is_some_and(|slot| is_swapped_out(slot, weapon_set));
            if swapped_out || (linked && group.slot != self.slot) {
                continue;
            }
            let (actives, _) = active_candidates(build, skills, group);
            for (active, candidate) in actives.iter().enumerate() {
                if index == self.group && active + 1 == group.main_active_skill as usize {
                    continue;
                }
                if candidate.is_triggered || !self.accepts(candidate) || (self.kind == LinkKind::AnySkill && group.source.is_some()) {
                    continue;
                }
                if let LinkKind::Event(rule) = self.kind {
                    let same = index == self.group;
                    if (rule.place == Place::SameGroup && !same) || (rule.place == Place::OtherGroup && same) {
                        continue;
                    }
                }
                let Some(compiled) = compile(&with_main_skill(build, index, active, weapon_set)) else {
                    continue;
                };
                let skill = &compiled.skill;
                if skill.is_triggered || skill.link_trigger.is_some() {
                    continue;
                }
                let weapon = match self.kind {
                    LinkKind::WandAttack => ModFlags::WAND,
                    LinkKind::BowAttackMana { .. } => ModFlags::BOW,
                    _ => ModFlags::empty(),
                };
                let fits = !matches!(self.kind, LinkKind::Event(rule) if !rule.weapon.is_empty() && !skill.flags.intersects(rule.weapon));
                if !fits || !skill.flags.contains(weapon) {
                    continue;
                }
                let cry = match self.kind {
                    LinkKind::Exerted(trigger) => {
                        let cries = &compiled.reservation.exerting_warcries;
                        let cry = cries.iter().find(|cry| cry.triggers == Some(trigger));
                        if cry.is_none() || !skill.can_be_exerted(build.game) {
                            continue;
                        }
                        cry.copied()
                    }
                    _ => None,
                };
                let out = calculate(&compiled, &[], &mut NoopBreakdown);
                if let LinkKind::Event(rule) = self.kind {
                    if out.mana_cost < rule.least_mana || out.life_cost < rule.least_life {
                        continue;
                    }
                }
                let halved = self.support_from_item
                    && skill.is_attack
                    && skill.off_hand.is_some()
                    && !skill.hits_with_both_weapons;
                let speed = out.hit_source.hit_speed;
                let placed = self.kind == LinkKind::AnySkill
                    && (skill.flags.contains(ModFlags::TOTEM)
                        || ["totem", "golem", "banner", "ballista"].iter().any(|flag| candidate.eff.has_base_flag(flag)));
                if best.as_ref().is_none_or(|top| speed > top.speed) {
                    best = Some(TriggerSource {
                        speed,
                        rate: speed / if halved { 2.0 } else { 1.0 },
                        unleashed: out.hit_source.unleashed.unwrap_or(1.0),
                        halved,
                        is_attack: skill.is_attack,
                        unrounded_mana_cost: out.unrounded_mana_cost,
                        hit_chance: out.hit_chance,
                        crit_chance: out.crit_chance,
                        action_speed: out.action_speed_mod,
                        cry,
                        repeats: 1.0
                            + compiled
                                .mod_db
                                .overlay(&[])
                                .sum(ModType::Base, self.repeat_count, &compiled.ctx, &mut NoopBreakdown)
                                .max(0.0),
                    });
                }
                if let Some(top) = best.as_mut().filter(|_| placed) {
                    let speed = 1.0 / (candidate.eff.cast_time + skill.cooldown).max(0.05);
                    top.speed = speed;
                    top.rate = speed / if top.halved { 2.0 } else { 1.0 };
                }
            }
        }
        best
    }

    fn counts_hits(&self) -> bool {
        match self.kind {
            LinkKind::Event(rule) => !rule.on_use,
            LinkKind::AttackCrit { .. } | LinkKind::AttackHit | LinkKind::LinkedMelee | LinkKind::Exerted(_) | LinkKind::AnyHit => true,
            _ => false,
        }
    }

    fn accepts(&self, candidate: &ActiveCandidate<'_>) -> bool {
        let eff = candidate.eff;
        if ["Triggered", "InbuiltTrigger", "OtherThingUsesSkill"].iter().any(|ty| eff.has_skill_type(ty)) {
            return false;
        }
        let is = |ty: &str| eff.has_skill_type(ty);
        match self.kind {
            LinkKind::AttackCrit { .. } | LinkKind::AttackHit | LinkKind::BowAttackMana { .. } => is("Attack"),
            LinkKind::LinkedMelee | LinkKind::Exerted(_) => is("Melee"),
            LinkKind::Event(rule) => {
                (rule.any_type.is_empty() || rule.any_type.iter().any(|ty| is(ty))) && rule.also.is_none_or(is)
            }
            LinkKind::WandAttack => is("Attack") && is("Projectile"),
            LinkKind::Movement => is("Movement") && is("Attack"),
            LinkKind::AnySkill => (is("Damage") || is("Attack") || is("Spell")) && !eff.has_base_flag("aura"),
            LinkKind::AnyHit => is("Damage") || is("Attack"),
            LinkKind::Hex { .. } => is("Hex"),
            LinkKind::Brand => eff.name == "Arcanist Brand",
            LinkKind::Snipe => eff.name == "Snipe",
            LinkKind::QueensDemand => eff.id == "QueensDemand",
            LinkKind::Channelling { .. } | LinkKind::CooldownOnly | LinkKind::OnDeath | LinkKind::OnBlock | LinkKind::Focus { .. } | LinkKind::Allied { .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct AddedCastTime {
    time: f64,
    speed_inc: f64,
    speed_more: f64,
}

impl AddedCastTime {
    fn seconds(self, buffed_inc: f64) -> f64 {
        let speed = (1.0 + (self.speed_inc + buffed_inc) / 100.0).max(0.0) * self.speed_more;
        self.time / ((speed * 100.0 + 0.5).floor() / 100.0).max(0.01)
    }
}

struct TriggerSource {
    speed: f64,
    rate: f64,
    unleashed: f64,
    halved: bool,
    is_attack: bool,
    unrounded_mana_cost: f64,
    hit_chance: f64,
    crit_chance: f64,
    action_speed: f64,
    cry: Option<ExertingWarcry>,
    repeats: f64,
}
