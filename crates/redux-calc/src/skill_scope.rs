use redux_core::{Game, Gem, SocketGroup};
use redux_data::{GrantedEffectDef, SkillDatabase, SkillModMapping};
use redux_mods::{
    EvalContext, KeywordFlags, LayeredModStore, ModDb, ModFlags, ModParser, ModTag, ModType, Modifier, NoopBreakdown, StatId,
};

use crate::cache_bridge::skill_name_cond;
use crate::gem_level::{GemRank, GemRanker, WeaponSetContext};
use crate::skill_eval::{apply_support_stat_vals, push_skill_mod, set_consumed_charge_effects};

const LOCAL_SOURCE: u32 = 430_000;

pub(crate) struct SupportGem<'a> {
    pub eff: &'a GrantedEffectDef,
    pub rank: GemRank,
}

pub(crate) struct SkillScope<'a> {
    pub ctx: EvalContext,
    pub local: Vec<Modifier>,
    pub supports: Vec<SupportGem<'a>>,
    pub mana_multiplier: f64,
    pub support_mana_reservation: Option<f64>,
    home: Option<&'a WeaponSetContext>,
    temporalis: StatId,
}

pub(crate) const TEMPORALIS_FLOOR: f64 = 0.1;

impl<'a> SkillScope<'a> {
    pub fn new(
        ranker: &GemRanker<'a>,
        gem: &Gem,
        eff: &GrantedEffectDef,
        rank: GemRank,
        ctx: &EvalContext,
        mod_db: &ModDb,
    ) -> Self {
        let GemRanker {
            build,
            skills,
            parser,
            group,
            home,
            ..
        } = *ranker;
        let mut ctx = home.map_or(ctx, |home| &home.ctx).clone();
        set_skill_identity(&mut ctx, parser, skills, eff);
        set_detonator(&mut ctx, parser, eff, mod_db);
        ctx.keyword_flags = KeywordFlags::empty();
        for (ty, kw) in [
            ("Attack", KeywordFlags::ATTACK),
            ("Spell", KeywordFlags::SPELL),
            ("Aura", KeywordFlags::AURA),
            ("AppliesCurse", KeywordFlags::CURSE),
            ("Warcry", KeywordFlags::WARCRY),
            ("Movement", KeywordFlags::MOVEMENT),
            ("Vaal", KeywordFlags::VAAL),
            ("Herald", KeywordFlags::HERALD),
            ("Fire", KeywordFlags::FIRE),
            ("Cold", KeywordFlags::COLD),
            ("Lightning", KeywordFlags::LIGHTNING),
            ("Chaos", KeywordFlags::CHAOS),
            ("Physical", KeywordFlags::PHYSICAL),
        ] {
            if eff.has_skill_type(ty) {
                ctx.keyword_flags |= kw;
            }
        }
        if eff.is_spell() {
            ctx.flags = ModFlags::SPELL | ModFlags::CAST;
        }

        let mut local = ModDb::default();
        let (own, _) = skills.eval_skill_stats(build.game, eff, rank.level, rank.quality, build.level);
        apply_support_stat_vals(skills, parser, eff, own, LOCAL_SOURCE, &mut local);
        for m in &eff.base_mods {
            if let SkillModMapping::Mod { name, ty, value: Some(v), flags, keyword_flags, global_effect: None, tags, .. } = m {
                push_skill_mod(parser, &mut local, name, ty, *v, *flags, *keyword_flags, tags, LOCAL_SOURCE);
            }
        }
        let mut supports = best_of_each(compatible_supports(build.game, skills, group, gem, eff).map(|(g, e)| {
            SupportGem { eff: e, rank: ranker.rank(g, e, &ctx, mod_db) }
        }));
        let slot = group.slot.as_deref();
        ranker.add_granted_supports(eff, &mut supports);
        local.extend(crate::skill_eval::mods_of_socketed_gem(build, slot, skills.gem_for_effect(&gem.gem_id, &eff.id), parser));
        let mut mana_multiplier = 1.0f64;
        let mut support_mana_reservation = None;
        for sup in &supports {
            let (stats, row) =
                skills.eval_skill_stats(build.game, sup.eff, sup.rank.level, sup.rank.quality, build.level);
            apply_support_stat_vals(skills, parser, sup.eff, stats, LOCAL_SOURCE, &mut local);
            crate::skill_eval::apply_support_base_mods(parser, sup.eff, LOCAL_SOURCE, &mut local);
            let pct = row.as_ref().and_then(|r| r.mana_multiplier).unwrap_or(0.0);
            mana_multiplier *= (1.0 + pct / 100.0).max(0.0);
            support_mana_reservation = row.and_then(|r| r.mana_reservation_percent).or(support_mana_reservation);
        }
        for (ty, kw) in [
            ("Aura", KeywordFlags::AURA),
            ("RemoteMined", KeywordFlags::MINE),
            ("Trapped", KeywordFlags::TRAP),
            ("ThrowsTrap", KeywordFlags::TRAP),
            ("TriggeredByTrap", KeywordFlags::TRAP),
            ("SummonsTotem", KeywordFlags::TOTEM),
        ] {
            if eff.has_skill_type(ty) || supports.iter().any(|sup| sup.eff.add_skill_types.iter().any(|added| added == ty)) {
                ctx.keyword_flags |= kw;
            }
        }
        for ty in supports.iter().flat_map(|sup| &sup.eff.add_skill_types) {
            if let Some(&id) = parser.skill_type_conds.get(ty) {
                ctx.set_condition(id, true);
            }
        }
        if let Some(cond) = parser.cond_id("SupportedBySpellslinger") {
            ctx.set_condition(cond, supports.iter().any(|sup| sup.eff.name == "Spellslinger"));
        }
        let mut scope = Self {
            ctx,
            local: local.into_modifiers(),
            supports,
            mana_multiplier,
            support_mana_reservation,
            home,
            temporalis: parser.stats.cooldown_from_temporalis,
        };
        let mut ctx = scope.ctx.clone();
        set_consumed_charge_effects(parser, &mut ctx, &scope.store(mod_db));
        scope.ctx = ctx;
        scope
    }

    pub fn store<'s>(&'s self, mod_db: &'s ModDb) -> LayeredModStore<'s, 's> {
        self.home.map_or(mod_db, |home| &home.mod_db).overlay(&self.local)
    }

    pub fn flag(&self, mod_db: &ModDb, stat: StatId) -> bool {
        self.store(mod_db).flag(stat, &self.ctx)
    }

    pub fn has_skill_type(&self, eff: &GrantedEffectDef, ty: &str) -> bool {
        eff.has_skill_type(ty) || self.supports.iter().any(|sup| sup.eff.add_skill_types.iter().any(|added| added == ty))
    }

    pub fn sum(&self, mod_db: &ModDb, ty: ModType, stat: StatId) -> f64 {
        self.store(mod_db)
            .sum(ty, stat, &self.ctx, &mut NoopBreakdown)
    }

    pub fn is_away(&self) -> bool {
        self.home.is_some()
    }

    pub fn gem_sum(&self, ty: ModType, stat: StatId) -> f64 {
        ModDb::default().overlay(&self.local).sum(ty, stat, &self.ctx, &mut NoopBreakdown)
    }

    pub fn more(&self, mod_db: &ModDb, stat: StatId) -> f64 {
        self.store(mod_db).more(stat, &self.ctx, &mut NoopBreakdown)
    }

    pub fn effect(&self, mod_db: &ModDb, stats: &[StatId]) -> f64 {
        let inc: f64 = stats.iter().map(|&s| self.sum(mod_db, ModType::Inc, s)).sum();
        let more: f64 = stats.iter().map(|&s| self.more(mod_db, s)).product();
        (1.0 + inc / 100.0).max(0.0) * more
    }

    pub fn fixed(&self, mod_db: &ModDb, stat: StatId) -> Option<f64> {
        self.store(mod_db).override_val(stat, &self.ctx, &mut NoopBreakdown)
    }

    pub fn cooldown(&self, mod_db: &ModDb, base: f64, stat: StatId) -> f64 {
        self.store(mod_db)
            .override_val(stat, &self.ctx, &mut NoopBreakdown)
            .unwrap_or_else(|| {
                let taken_off = if base > 0.0 { self.sum(mod_db, ModType::Base, self.temporalis) } else { 0.0 };
                let cooldown =
                    (base + self.sum(mod_db, ModType::Base, stat) + taken_off) / self.effect(mod_db, &[stat]).max(0.05);
                if taken_off != 0.0 { cooldown.max(TEMPORALIS_FLOOR) } else { cooldown }
            })
    }

    pub fn magnitude(&self, mod_db: &ModDb, parser: &ModParser) -> f64 {
        self.effect(mod_db, &[parser.stats.skill_magnitude])
    }
}

pub(crate) fn set_skill_identity(
    ctx: &mut EvalContext,
    parser: &ModParser,
    skills: &SkillDatabase,
    eff: &GrantedEffectDef,
) {
    for ty in &eff.skill_types {
        if let Some(&id) = parser.skill_type_conds.get(ty) {
            ctx.set_condition(id, true);
        }
    }
    let base = ["AltX", "AltY", "AltZ"]
        .iter()
        .find_map(|suffix| eff.id.strip_suffix(suffix))
        .and_then(|id| skills.effects.get(id));
    for name in std::iter::once(&eff.name).chain(base.map(|b| &b.name)) {
        if let Some(id) = parser.cond_id(&skill_name_cond(&name.to_ascii_lowercase())) {
            ctx.set_condition(id, true);
        }
    }
}

pub(crate) fn set_detonator(ctx: &mut EvalContext, parser: &ModParser, eff: &GrantedEffectDef, mod_db: &ModDb) {
    let burns_area = eff.has_skill_type("Area") && eff.has_skill_type("Fire") && !eff.has_skill_type("Persistent");
    if burns_area && mod_db.overlay(&[]).flag(parser.stats.fire_areas_detonate, ctx) {
        if let Some(&id) = parser.skill_type_conds.get("Detonator") {
            ctx.set_condition(id, true);
        }
    }
}

pub(crate) fn compatible_supports<'a>(
    game: Game,
    skills: &'a SkillDatabase,
    group: &'a SocketGroup,
    gem: &Gem,
    eff: &GrantedEffectDef,
) -> impl Iterator<Item = (&'a Gem, &'a GrantedEffectDef)> {
    let own = std::ptr::from_ref(gem);
    let candidates: Vec<(&Gem, &GrantedEffectDef)> = group
        .gems
        .iter()
        .filter(|g| g.enabled && !std::ptr::eq(*g, own))
        .flat_map(|g| {
            let own = skills.resolve_effect(&g.skill_id, &g.gem_id, g.variant_id.as_deref(), &g.name_spec);
            let own_id = own.map_or("", |e| e.id.as_str());
            let paired = skills.granted_effects(&g.gem_id, g.variant_id.as_deref(), own_id).filter(move |e| e.id != own_id);
            own.into_iter()
                .chain(paired)
                .filter(|e| e.support)
                .map(move |e| (g, e))
        })
        .collect();
    let accepted = accepted_supports(game, eff, &candidates.iter().map(|(_, sup)| *sup).collect::<Vec<_>>());
    candidates
        .into_iter()
        .zip(accepted)
        .filter_map(|(c, ok)| ok.then_some(c))
}

pub(crate) fn best_of_each<'a>(supports: impl Iterator<Item = SupportGem<'a>>) -> Vec<SupportGem<'a>> {
    let mut best: Vec<SupportGem> = Vec::new();
    for sup in supports {
        let power = |sup: &SupportGem| (sup.rank.level, sup.rank.quality.percent);
        match best.iter_mut().find(|kept| kept.eff.id == sup.eff.id) {
            Some(kept) if power(&sup) > power(kept) => *kept = sup,
            Some(_) => {}
            None => best.push(sup),
        }
    }
    let replaced: Vec<bool> = best.iter().map(|sup| best.iter().any(|other| other.eff.is_awakened_form_of(sup.eff))).collect();
    let mut replaced = replaced.into_iter();
    best.retain(|_| !replaced.next().unwrap_or(false));
    best
}

pub(crate) fn replaced_by_later<'a>(support: &GrantedEffectDef, mut later: impl Iterator<Item = &'a GrantedEffectDef>) -> bool {
    later.any(|later| later.id != support.id && later.gem_families.iter().any(|family| support.gem_families.contains(family)))
}

const BLADE_ERUPTION: &str = "SupportBladeEruptionPlayer";
const BURIED_BLADES: &str = "CreatesBuriedBlades";

pub(crate) fn accepted_supports(game: Game, eff: &GrantedEffectDef, candidates: &[&GrantedEffectDef]) -> Vec<bool> {
    let mut types = std::borrow::Cow::Borrowed(eff.skill_types.as_slice());
    let creates_blades = eff.has_skill_type(BURIED_BLADES);
    let accepts = |sup: &GrantedEffectDef, types: &[String]| {
        if sup.id != BLADE_ERUPTION {
            return sup.can_support_as(game, eff, types);
        }
        let before: Vec<String> = types.iter().filter(|&ty| ty != BURIED_BLADES || creates_blades).cloned().collect();
        GrantedEffectDef { ignore_minion_types: true, ..sup.clone() }.can_support_as(game, eff, &before)
    };
    if let Some(alone) = candidates.iter().position(|sup| sup.id == "SupportConstriction" && accepts(sup, &types)) {
        return (0..candidates.len()).map(|index| index == alone).collect();
    }
    loop {
        let known = types.len();
        for sup in candidates {
            if accepts(sup, &types) {
                for ty in &sup.add_skill_types {
                    if !types.contains(ty) {
                        types.to_mut().push(ty.clone());
                    }
                }
            }
        }
        // PoB's PoE1 code only ever makes one pass, so gem order matters there.
        if game == Game::Poe1 || types.len() == known {
            break;
        }
    }
    let replaced = |index: usize| {
        game == Game::Poe2
            && replaced_by_later(candidates[index], candidates[index + 1..].iter().copied())
    };
    candidates
        .iter()
        .enumerate()
        .map(|(index, sup)| !replaced(index) && accepts(sup, &types))
        .collect()
}

pub(crate) fn fine_name<'a>(name: &'a str, ty: &str) -> &'a str {
    if ty == "BASE" { name } else { "" }
}

pub(crate) fn scale_mod_value(parser: &ModParser, m: &Modifier, scale: f64) -> f64 {
    let stat = m.stat.minion_stat().unwrap_or(m.stat);
    let digits = crate::passive_radius::fine_bases(parser).into_iter().find(|(fine, _)| m.ty == ModType::Base && *fine == stat);
    let name = match digits {
        Some((_, 2)) => "CritChance",
        Some(_) => "LifeRegen",
        None => "",
    };
    // PoB scales a share of a stat as the number 1; the parser moves its percent into the value.
    if m.tags.iter().any(|tag| matches!(tag, ModTag::PercentStat { percent, .. } if *percent == 1.0)) {
        return m.value * scale_buff_value(name, 1.0, scale);
    }
    scale_buff_value(name, m.value, scale)
}

impl SkillScope<'_> {
    pub(crate) fn shares_warcry_buffs(&self) -> bool {
        !self.supports.iter().any(|sup| sup.eff.id == "SupportAutoexertion")
    }
}

pub(crate) fn scale_buff_value(name: &str, value: f64, scale: f64) -> f64 {
    if (scale - 1.0).abs() < 1e-9 {
        return value;
    }
    let precision = match name {
        "CritChance" | "SelfCritChance" => 2,
        _ if name.contains("Damage") && name.ends_with("Leech") => 2,
        _ if name.contains("Percent") && (name.contains("Regen") || name.contains("Degen")) => 2,
        _ if name.ends_with("Regen") || name.ends_with("Degen") => 1,
        _ if value.fract() != 0.0 => 1,
        _ => return ((value * scale * 100.0).round() / 100.0).trunc(),
    };
    let power = 10f64.powi(precision);
    (value * scale * power).floor() / power
}
