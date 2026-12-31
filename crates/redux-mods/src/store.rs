use smallvec::SmallVec;

use crate::{AilmentSteps, Buildup, BuildupSteps, CondId, DamagingAilment, DrainSteps, HitSteps, KeywordFlags, LeechSteps, ModFlags, ModTag, ModType, Modifier, StatId};

#[derive(Clone, Debug)]
pub struct BreakdownEntry {
    pub stat: StatId,
    pub ty: ModType,
    pub effective_value: f64,
    pub source_id: u32,
}

pub trait BreakdownSink {
    const RECORDS: bool = false;
    #[inline(always)]
    fn begin(&mut self, _stat: StatId, _ty: ModType) {}
    fn record(&mut self, stat: StatId, ty: ModType, effective_value: f64, source_id: u32);
    fn minion_sink(&mut self) -> Option<&mut Self> {
        None
    }
    fn off_hand_sink(&mut self) -> Option<&mut Self> {
        None
    }
    /// Calculated numbers under PoB's output names.
    #[inline(always)]
    fn outputs<const N: usize>(&mut self, _values: [(&'static str, f64); N]) {}
    /// Like `outputs`, for numbers that each weapon has of its own.
    #[inline(always)]
    fn hit_outputs<const N: usize>(&mut self, _values: [(&'static str, f64); N]) {}
    /// Bonuses every character has that are not in the store, with PoB's name for where they come from.
    #[inline(always)]
    fn inherent<const N: usize>(&mut self, _bonuses: [(StatId, ModType, f64, &'static str); N]) {}
    /// Like `inherent`, for character bonuses that count for the chosen skill only.
    #[inline(always)]
    fn scoped_inherent<const N: usize>(&mut self, _bonuses: [(StatId, ModType, f64, &'static str); N]) {}
    /// Like `inherent`, for bonuses PoB adds to the skill while it calculates.
    #[inline(always)]
    fn skill_inherent<const N: usize>(&mut self, _bonuses: [(StatId, ModType, f64, &'static str); N]) {}
    /// The conditions and multipliers the calculation ended with.
    #[inline(always)]
    fn context(&mut self, _ctx: &EvalContext) {}
    #[inline(always)]
    fn modifiers(&mut self, _of_minion: &ModDb) {}
    #[inline(always)]
    fn hit_steps(&mut self, _steps: HitSteps) {}
    #[inline(always)]
    fn ailment_steps(&mut self, _ailment: DamagingAilment, _steps: AilmentSteps) {}
    #[inline(always)]
    fn leech_steps(&mut self, _steps: LeechSteps) {}
    #[inline(always)]
    fn drain_steps(&mut self, _steps: DrainSteps) {}
    #[inline(always)]
    fn buildup_steps(&mut self, _kind: Buildup, _steps: BuildupSteps) {}
}

#[derive(Default, Clone, Copy)]
pub struct NoopBreakdown;

impl BreakdownSink for NoopBreakdown {
    #[inline(always)]
    fn record(&mut self, _stat: StatId, _ty: ModType, _effective_value: f64, _source_id: u32) {}
}

#[derive(Default, Clone, Debug)]
pub struct RecordingBreakdown {
    pub entries: Vec<BreakdownEntry>,
    pub outputs: Vec<(&'static str, f64)>,
    pub hit_outputs: Vec<(&'static str, f64)>,
    pub inherent: Vec<InherentBonus>,
    pub context: Option<EvalContext>,
    pub modifiers: Option<Box<ModDb>>,
    pub hit_steps: Option<Box<HitSteps>>,
    pub ailment_steps: Vec<(DamagingAilment, AilmentSteps)>,
    pub leech_steps: Option<Box<LeechSteps>>,
    pub drain_steps: Option<Box<DrainSteps>>,
    pub buildup_steps: Vec<(Buildup, BuildupSteps)>,
    pub off_hand: Option<Box<RecordingBreakdown>>,
    pub minion: Option<Box<RecordingBreakdown>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BonusScope {
    Character,
    CharacterForSkill,
    Skill,
}

/// Energy Shield that the character gains from its block chance or its resistances.
pub const SHIELD_FROM_DEFENCES: &str = "Defences";

#[derive(Clone, Copy, Debug)]
pub struct InherentBonus {
    pub stat: StatId,
    pub ty: ModType,
    pub value: f64,
    pub source: &'static str,
    pub scope: BonusScope,
}

impl RecordingBreakdown {
    fn add_inherent<const N: usize>(&mut self, bonuses: [(StatId, ModType, f64, &'static str); N], scope: BonusScope) {
        let given = bonuses.into_iter().filter(|bonus| bonus.2 != 0.0);
        self.inherent.extend(given.map(|(stat, ty, value, source)| InherentBonus { stat, ty, value, source, scope }));
    }
}

impl BreakdownSink for RecordingBreakdown {
    const RECORDS: bool = true;

    fn record(&mut self, stat: StatId, ty: ModType, effective_value: f64, source_id: u32) {
        self.entries.push(BreakdownEntry {
            stat,
            ty,
            effective_value,
            source_id,
        });
    }

    fn minion_sink(&mut self) -> Option<&mut Self> {
        Some(self.minion.get_or_insert_default())
    }

    fn off_hand_sink(&mut self) -> Option<&mut Self> {
        Some(self.off_hand.get_or_insert_default())
    }

    fn outputs<const N: usize>(&mut self, values: [(&'static str, f64); N]) {
        self.outputs.extend(values);
    }

    fn hit_outputs<const N: usize>(&mut self, values: [(&'static str, f64); N]) {
        self.hit_outputs.extend(values);
    }

    fn inherent<const N: usize>(&mut self, bonuses: [(StatId, ModType, f64, &'static str); N]) {
        self.add_inherent(bonuses, BonusScope::Character);
    }

    fn scoped_inherent<const N: usize>(&mut self, bonuses: [(StatId, ModType, f64, &'static str); N]) {
        self.add_inherent(bonuses, BonusScope::CharacterForSkill);
    }

    fn skill_inherent<const N: usize>(&mut self, bonuses: [(StatId, ModType, f64, &'static str); N]) {
        self.add_inherent(bonuses, BonusScope::Skill);
    }

    fn context(&mut self, ctx: &EvalContext) {
        self.context = Some(ctx.clone());
    }

    fn modifiers(&mut self, of_minion: &ModDb) {
        self.modifiers = Some(Box::new(of_minion.clone()));
    }

    fn leech_steps(&mut self, steps: LeechSteps) {
        self.leech_steps = Some(Box::new(steps));
    }

    fn drain_steps(&mut self, steps: DrainSteps) {
        self.drain_steps = Some(Box::new(steps));
    }

    fn buildup_steps(&mut self, kind: Buildup, steps: BuildupSteps) {
        self.buildup_steps.push((kind, steps));
    }

    fn hit_steps(&mut self, steps: HitSteps) {
        self.hit_steps = Some(Box::new(steps));
    }

    fn ailment_steps(&mut self, ailment: DamagingAilment, steps: AilmentSteps) {
        self.ailment_steps.push((ailment, steps));
    }
}

#[derive(Default, Clone, Debug)]
pub struct EvalContext {
    pub flags: ModFlags,
    pub keyword_flags: KeywordFlags,
    pub conditions: Vec<bool>,
    pub stat_values: Vec<f64>,
}

impl EvalContext {
    pub fn with_flags(flags: ModFlags, keyword_flags: KeywordFlags) -> Self {
        Self {
            flags,
            keyword_flags,
            conditions: Vec::new(),
            stat_values: Vec::new(),
        }
    }

    pub fn set_condition(&mut self, id: CondId, value: bool) {
        let idx = id.0 as usize;
        if idx >= self.conditions.len() {
            self.conditions.resize(idx + 1, false);
        }
        self.conditions[idx] = value;
    }

    pub fn set_stat_value(&mut self, id: StatId, value: f64) {
        let idx = id.0 as usize;
        if idx >= self.stat_values.len() {
            self.stat_values.resize(idx + 1, f64::NAN);
        }
        self.stat_values[idx] = value;
    }

    #[inline(always)]
    pub fn condition(&self, id: CondId) -> bool {
        self.conditions.get(id.0 as usize).copied().unwrap_or(false)
    }

    #[inline(always)]
    pub fn stat_value(&self, id: StatId) -> f64 {
        self.stat_values
            .get(id.0 as usize)
            .copied()
            .filter(|v| !v.is_nan())
            .unwrap_or(0.0)
    }

    #[inline(always)]
    pub fn stat_value_opt(&self, id: StatId) -> Option<f64> {
        self.stat_values
            .get(id.0 as usize)
            .copied()
            .filter(|v| !v.is_nan())
    }
}

#[derive(Default, Clone, Debug)]
pub struct ModDb {
    buckets: Vec<Vec<Modifier>>,
    minion: Vec<Modifier>,
    aura_grants: Vec<Modifier>,
    mercenary: Vec<Modifier>,
    pub single_skill_list: bool,
}

impl ModDb {
    pub fn with_stat_capacity(stats: usize) -> Self {
        Self {
            buckets: vec![Vec::new(); stats],
            minion: Vec::new(),
            aura_grants: Vec::new(),
            mercenary: Vec::new(),
            single_skill_list: false,
        }
    }

    pub fn every(&self) -> impl Iterator<Item = &Modifier> {
        self.buckets.iter().flatten()
    }

    pub fn minion_mods(&self) -> &[Modifier] {
        &self.minion
    }

    pub fn mercenary_mods(&self) -> &[Modifier] {
        &self.mercenary
    }

    pub fn aura_grants(&self) -> &[Modifier] {
        &self.aura_grants
    }

    pub fn add(&mut self, modifier: Modifier) {
        if modifier.stat.minion_stat().is_some() {
            self.minion.push(modifier);
            return;
        }
        if modifier.stat.aura_grant_stat().is_some() {
            self.aura_grants.push(modifier);
            return;
        }
        if modifier.stat.mercenary_stat().is_some() {
            self.mercenary.push(modifier);
            return;
        }
        let idx = modifier.stat.0 as usize;
        if idx >= self.buckets.len() {
            self.buckets.resize_with(idx + 1, Vec::new);
        }
        self.buckets[idx].push(modifier);
    }

    pub fn extend<I: IntoIterator<Item = Modifier>>(&mut self, iter: I) {
        for m in iter {
            self.add(m);
        }
    }

    pub fn drop_source(&mut self, stat: StatId, source: u32) {
        if let Some(mods) = self.buckets.get_mut(stat.0 as usize) {
            mods.retain(|m| m.source_id != source);
        }
    }

    pub fn into_modifiers(self) -> Vec<Modifier> {
        self.buckets.into_iter().flatten().collect()
    }

    #[inline(always)]
    pub fn slice(&self, stat: StatId) -> &[Modifier] {
        self.buckets
            .get(stat.0 as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn overlay<'base, 'ov>(&'base self, overlay: &'ov [Modifier]) -> LayeredModStore<'base, 'ov> {
        LayeredModStore {
            base: self,
            overlay,
        }
    }
}

pub const BUFF_SOURCES: std::ops::Range<u32> = 300_000..350_000;
pub const SKILL_SOURCES: std::ops::Range<u32> = 400_000..450_000;
pub const TRIGGER_BONUS_SOURCE: u32 = 440_000;
pub const BONUS_EFFECT_SOURCE: u32 = 960_000;

fn nearest_percent(multiplier: f64) -> f64 {
    (multiplier * 100.0 + 0.5).floor() / 100.0
}

#[inline(always)]
fn tag_scale(tags: &[ModTag], value: f64, ctx: &EvalContext) -> Option<f64> {
    let mut scale = 1.0;
    let mut uncounted = 1.0;
    for tag in tags {
        match *tag {
            ModTag::Condition { id, neg } => {
                if ctx.condition(id) == neg {
                    return None;
                }
            }
            ModTag::Multiplier { stat, div, limit } => {
                let mut mult = (ctx.stat_value(stat) / div).floor();
                if let Some(cap) = limit {
                    mult = mult.min(cap);
                }
                if mult <= 0.0 {
                    return None;
                }
                uncounted = scale;
                scale *= mult;
            }
            ModTag::CountLimit(stat) => {
                if let Some(cap) = ctx.stat_value_opt(stat) {
                    scale = scale.min(uncounted * cap);
                }
            }
            ModTag::TotalLimitStat(stat) => {
                if let Some(cap) = ctx.stat_value_opt(stat) {
                    scale = scale.min(cap / value.abs().max(1e-9));
                }
            }
            ModTag::TotalLimit(limit) | ModTag::SharedLimit { limit, .. } => scale = scale.min(limit / value.abs().max(1e-9)),
            ModTag::PercentStat { stat, percent } => {
                let v = ctx.stat_value(stat) * (percent / 100.0);
                if v <= 0.0 || value == 0.0 {
                    return None;
                }
                scale = (value * scale * v).ceil() / value;
            }
            ModTag::UnroundedPercentStat { stat, percent } => {
                let v = ctx.stat_value(stat) * (percent / 100.0);
                if v <= 0.0 {
                    return None;
                }
                scale *= v;
            }
            ModTag::StatThreshold {
                stat,
                threshold,
                upper,
            } => {
                let v = ctx.stat_value_opt(stat)?;
                if upper {
                    if v > threshold {
                        return None;
                    }
                } else if v < threshold {
                    return None;
                }
            }
            ModTag::StatCompare { stat, other, upper } => {
                let (v, limit) = (ctx.stat_value_opt(stat)?, ctx.stat_value_opt(other)?);
                if (upper && v > limit) || (!upper && v < limit) {
                    return None;
                }
            }
            ModTag::MinionSide | ModTag::AllySide => {}
            ModTag::Ramp { stat, from, to } => {
                let v = ctx.stat_value_opt(stat)?;
                let (x0, y0) = (f64::from(from.0), f64::from(from.1));
                let (x1, y1) = (f64::from(to.0), f64::from(to.1));
                scale *= if v <= x0 {
                    y0
                } else if v >= x1 {
                    y1
                } else {
                    y0 + (y1 - y0) * (v - x0) / (x1 - x0)
                };
            }
        }
    }
    Some(scale)
}

impl Modifier {
    pub fn on_minion(mut self) -> Self {
        self.stat = self.stat.on_minion();
        self.tags.insert(0, ModTag::MinionSide);
        self
    }

    pub fn on_ally(mut self) -> Self {
        self.stat = self.stat.on_minion();
        self.tags.insert(0, ModTag::AllySide);
        self
    }

    pub fn reaches_allies(&self) -> bool {
        self.tags.contains(&ModTag::AllySide)
    }

    pub fn applies(&self, ctx: &EvalContext) -> bool {
        tag_scale(&self.tags, self.value, ctx).is_some_and(|scale| scale != 0.0)
    }

    pub fn settle(&self, player: &EvalContext) -> Option<Self> {
        let side = self.tags.iter().position(|t| matches!(t, ModTag::MinionSide | ModTag::AllySide));
        let (outer, inner) = match side {
            Some(at) => (&self.tags[..at], &self.tags[at + 1..]),
            None => (&self.tags[..], &[][..]),
        };
        Some(Self {
            stat: self.stat.minion_stat().or(self.stat.aura_grant_stat()).or(self.stat.mercenary_stat()).unwrap_or(self.stat),
            value: match (self.ty, outer) {
                (ModType::Override, [ModTag::Multiplier { stat, div, limit: None }]) => {
                    self.value * (player.stat_value(*stat) / div).floor()
                }
                _ => self.value * tag_scale(outer, self.value, player)?,
            },
            tags: outer.iter().filter(|tag| matches!(tag, ModTag::SharedLimit { .. })).chain(inner).copied().collect(),
            ..self.clone()
        })
    }
}

#[derive(Clone, Copy)]
pub struct LayeredModStore<'base, 'ov> {
    base: &'base ModDb,
    overlay: &'ov [Modifier],
}

impl<'base, 'ov> LayeredModStore<'base, 'ov> {
    pub fn depends_on(&self, cond: CondId) -> bool {
        self.base.buckets.iter().flatten().chain(self.overlay).any(|m| {
            m.tags.iter().any(|&tag| matches!(tag, ModTag::Condition { id, .. } if id == cond))
        })
    }

    #[inline(always)]
    fn eval_mod(m: &Modifier, ctx: &EvalContext) -> Option<f64> {
        if !ctx.flags.matches(m.flags) || !ctx.keyword_flags.matches_any(m.keyword_flags) {
            return None;
        }
        Some(m.value * tag_scale(&m.tags, m.value, ctx)?)
    }

    #[inline(always)]
    pub fn for_each_matching<F>(&self, stat: StatId, ty: ModType, ctx: &EvalContext, mut f: F)
    where
        F: FnMut(f64, u32),
    {
        self.each_modifier(stat, ty, ctx, |m, value| f(value, m.source_id));
    }

    #[inline]
    pub fn each_modifier<F>(&self, stat: StatId, ty: ModType, ctx: &EvalContext, mut f: F)
    where
        F: FnMut(&Modifier, f64),
    {
        let mut totals: SmallVec<[(u32, f64); 2]> = SmallVec::new();
        let mut within_shared_limit = |m: &Modifier, v: f64| {
            let shared = m.tags.iter().find_map(|tag| match *tag {
                ModTag::SharedLimit { limit, key } => Some((limit, key)),
                _ => None,
            });
            shared.map_or(v, |(limit, key)| {
                let at = totals.iter().position(|(own, _)| *own == key).unwrap_or_else(|| {
                    totals.push((key, 0.0));
                    totals.len() - 1
                });
                let left = v.min((limit - totals[at].1).max(0.0));
                totals[at].1 += left;
                left
            })
        };
        for m in self.base.slice(stat) {
            if m.ty == ty {
                if let Some(v) = Self::eval_mod(m, ctx) {
                    f(m, within_shared_limit(m, v));
                }
            }
        }
        for m in self.overlay {
            if m.stat == stat && m.ty == ty {
                if let Some(v) = Self::eval_mod(m, ctx) {
                    f(m, within_shared_limit(m, v));
                }
            }
        }
    }

    pub fn sum<B: BreakdownSink>(
        &self,
        ty: ModType,
        stat: StatId,
        ctx: &EvalContext,
        sink: &mut B,
    ) -> f64 {
        let mut total = 0.0;
        sink.begin(stat, ty);
        self.for_each_matching(stat, ty, ctx, |v, src| {
            total += v;
            sink.record(stat, ty, v, src);
        });
        total
    }

    pub fn more<B: BreakdownSink>(
        &self,
        stat: StatId,
        ctx: &EvalContext,
        sink: &mut B,
    ) -> f64 {
        self.more_with(stat, ctx, 1.0, 1.0, sink)
    }

    /// `stat` lists every multiplier in `shared` too, but the two names round separately.
    pub fn more_beside(&self, stat: StatId, shared: StatId, ctx: &EvalContext) -> f64 {
        let mut shared_mods: Vec<(f64, u32)> = Vec::new();
        self.for_each_matching(shared, ModType::More, ctx, |v, src| shared_mods.push((v, src)));
        let product = |mods: &[(f64, u32)]| mods.iter().map(|(v, _)| (1.0 + v / 100.0).max(0.0)).product::<f64>();
        let shared_more = nearest_percent(product(&shared_mods));
        let mut own: Vec<(f64, u32)> = Vec::new();
        self.for_each_matching(stat, ModType::More, ctx, |v, src| {
            match shared_mods.iter().position(|&found| found == (v, src)) {
                Some(index) => {
                    shared_mods.swap_remove(index);
                }
                None => own.push((v, src)),
            }
        });
        nearest_percent(product(&own)) * shared_more
    }

    pub fn skill_more_with(&self, stat: StatId, ctx: &EvalContext, extra: f64) -> f64 {
        let mut skill = 1.0;
        self.for_each_matching(stat, ModType::More, ctx, |v, src| {
            if SKILL_SOURCES.contains(&src) {
                skill *= (1.0 + v / 100.0).max(0.0);
            }
        });
        nearest_percent(skill * extra) / nearest_percent(skill).max(0.01)
    }

    pub fn more_with<B: BreakdownSink>(
        &self,
        stat: StatId,
        ctx: &EvalContext,
        mut during_calc: f64,
        mut character: f64,
        sink: &mut B,
    ) -> f64 {
        let mut skill = 1.0;
        sink.begin(stat, ModType::More);
        self.for_each_matching(stat, ModType::More, ctx, |v, src| {
            let side = match src {
                TRIGGER_BONUS_SOURCE => &mut during_calc,
                _ if SKILL_SOURCES.contains(&src) => &mut skill,
                _ => &mut character,
            };
            *side *= (1.0 + v / 100.0).max(0.0);
            sink.record(stat, ModType::More, v, src);
        });
        let from_skill = if self.base.single_skill_list {
            nearest_percent(skill * during_calc)
        } else {
            nearest_percent(skill) * nearest_percent(during_calc)
        };
        from_skill * nearest_percent(character)
    }

    /// Added damage of `types` when one type gathers it all. The hit of a skill with `keeps_own` stays with its own type.
    pub fn gathered_added(&self, own: StatId, types: &[StatId], gathers: bool, keeps_own: bool, ctx: &EvalContext) -> f64 {
        let mut total = 0.0;
        for &stat in types {
            self.for_each_matching(stat, ModType::Base, ctx, |value, source| {
                let of_skill = keeps_own && source == SKILL_SOURCES.start;
                if of_skill && stat == own || !of_skill && gathers {
                    total += value;
                }
            });
        }
        total
    }

    pub fn shared_values(&self, ty: ModType, a: StatId, b: StatId, ctx: &EvalContext) -> Vec<f64> {
        let mut from_a = Vec::new();
        self.for_each_matching(a, ty, ctx, |v, src| from_a.push((v, src)));
        let mut shared = Vec::new();
        self.for_each_matching(b, ty, ctx, |v, src| {
            if let Some(at) = from_a.iter().position(|own| *own == (v, src)) {
                from_a.swap_remove(at);
                shared.push(v);
            }
        });
        shared
    }

    pub fn flag(&self, stat: StatId, ctx: &EvalContext) -> bool {
        let mut found = false;
        self.for_each_matching(stat, ModType::Flag, ctx, |v, _| {
            if v != 0.0 {
                found = true;
            }
        });
        found
    }

    pub fn override_val<B: BreakdownSink>(
        &self,
        stat: StatId,
        ctx: &EvalContext,
        sink: &mut B,
    ) -> Option<f64> {
        let mut best: Option<(f64, u32)> = None;
        self.for_each_matching(stat, ModType::Override, ctx, |v, src| {
            best = Some((v, src));
        });
        if let Some((v, src)) = best {
            sink.record(stat, ModType::Override, v, src);
            Some(v)
        } else {
            None
        }
    }

    pub fn highest(&self, stat: StatId, ctx: &EvalContext) -> f64 {
        let mut best = 0.0f64;
        self.for_each_matching(stat, ModType::Override, ctx, |v, _| best = best.max(v));
        best
    }

    pub fn largest_base(&self, stat: StatId, ctx: &EvalContext) -> f64 {
        let mut best = 0.0f64;
        self.for_each_matching(stat, ModType::Base, ctx, |v, _| best = best.max(v.abs()));
        best
    }

    pub fn calc_value<B: BreakdownSink>(
        &self,
        stat: StatId,
        base_add: f64,
        ctx: &EvalContext,
        sink: &mut B,
    ) -> f64 {
        if let Some(ov) = self.override_val(stat, ctx, sink) {
            return ov;
        }
        let base = base_add + self.sum(ModType::Base, stat, ctx, sink);
        let inc = self.sum(ModType::Inc, stat, ctx, sink);
        let more = self.more(stat, ctx, sink);
        let mut val = base * (1.0 + inc / 100.0).max(0.0) * more;
        let mut min_bound: Option<f64> = None;
        self.for_each_matching(stat, ModType::Min, ctx, |v, _| {
            min_bound = Some(min_bound.map_or(v, |curr| curr.max(v)));
        });
        let mut max_bound: Option<f64> = None;
        self.for_each_matching(stat, ModType::Max, ctx, |v, _| {
            max_bound = Some(max_bound.map_or(v, |curr| curr.min(v)));
        });
        if let Some(lo) = min_bound {
            val = val.max(lo);
        }
        if let Some(hi) = max_bound {
            val = val.min(hi);
        }
        val
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatInterner;
    use bumpalo::Bump;
    use rayon::prelude::*;

    #[test]
    fn one_type_gathers_added_damage_but_not_the_hit_of_the_skill() {
        let mut interner = StatInterner::new();
        let [fire, cold] = ["FireMin", "ColdMin"].map(|name| interner.intern(name));
        let mut db = ModDb::with_stat_capacity(interner.len());
        for (stat, value, source) in [(fire, 600.0, SKILL_SOURCES.start), (fire, 12.0, 1), (cold, 500.0, SKILL_SOURCES.start), (cold, 5.0, 1)] {
            db.add(Modifier::new(stat, ModType::Base, value).with_source(source));
        }
        let ctx = EvalContext::default();
        let store = db.overlay(&[]);
        assert_eq!(store.gathered_added(cold, &[fire, cold], true, true, &ctx), 517.0);
        assert_eq!(store.gathered_added(fire, &[fire], false, true, &ctx), 600.0);
        assert_eq!(store.gathered_added(cold, &[fire, cold], true, false, &ctx), 1117.0);
        assert_eq!(store.gathered_added(fire, &[fire], false, false, &ctx), 0.0);
    }

    #[test]
    fn aggregates_base_inc_more_conditions_and_overlay() {
        let mut interner = StatInterner::new();
        let life = interner.intern("Life");
        let str_stat = interner.intern("Str");
        let low_life = CondId(0);

        let mut db = ModDb::with_stat_capacity(interner.len());
        db.add(Modifier::new(life, ModType::Base, 50.0).with_source(1));
        db.add(Modifier::new(life, ModType::Inc, 100.0).with_source(2));
        db.add(Modifier::new(life, ModType::More, 20.0).with_source(3));
        db.add(
            Modifier::new(life, ModType::Base, 1.0)
                .with_source(4)
                .with_tag(ModTag::Multiplier {
                    stat: str_stat,
                    div: 2.0,
                    limit: None,
                }),
        );
        db.add(
            Modifier::new(life, ModType::Inc, 50.0)
                .with_source(5)
                .with_tag(ModTag::Condition {
                    id: low_life,
                    neg: false,
                }),
        );

        let mut ctx = EvalContext::default();
        ctx.set_stat_value(str_stat, 100.0);

        let mut sink = RecordingBreakdown::default();
        let base_life = db.overlay(&[]).calc_value(life, 100.0, &ctx, &mut sink);
        assert!((base_life - 480.0).abs() < 1e-9);
        assert_eq!(sink.entries.len(), 4);

        let extra = [Modifier::new(life, ModType::Inc, 10.0).with_source(99)];
        let with_node = db
            .overlay(&extra)
            .calc_value(life, 100.0, &ctx, &mut NoopBreakdown);
        assert!((with_node - 504.0).abs() < 1e-9);
    }

    #[test]
    fn a_share_of_a_stat_scaled_down_to_nothing_adds_nothing() {
        let mut interner = StatInterner::new();
        let (damage, flask) = (interner.intern("PhysicalMin"), interner.intern("LifeFlaskRecovery"));
        let mut ctx = EvalContext::default();
        ctx.set_stat_value(flask, 900.0);
        let mut db = ModDb::with_stat_capacity(interner.len());
        for value in [12.0, 0.0] {
            db.add(Modifier::new(damage, ModType::Base, value).with_tag(ModTag::PercentStat { stat: flask, percent: 1.0 }));
        }
        assert_eq!(db.overlay(&[]).sum(ModType::Base, damage, &ctx, &mut NoopBreakdown), 108.0);
    }

    #[test]
    fn a_shared_limit_holds_for_every_source_and_on_the_minion() {
        let mut interner = StatInterner::new();
        let (dot, jewels) = (interner.intern("DotMultiplier"), interner.intern("Jewels"));
        let mut ctx = EvalContext::default();
        ctx.set_stat_value(jewels, 5.0);
        let gaze = |key| {
            Modifier::new(dot, ModType::Base, 6.0)
                .with_tag(ModTag::Multiplier { stat: jewels, div: 1.0, limit: None })
                .with_tag(ModTag::SharedLimit { limit: 30.0, key })
        };
        let total = |mods: Vec<Modifier>| {
            let mut db = ModDb::with_stat_capacity(interner.len());
            db.extend(mods);
            db.overlay(&[]).sum(ModType::Base, dot, &ctx, &mut NoopBreakdown)
        };
        assert_eq!(total(vec![gaze(1), gaze(1)]), 30.0);
        assert_eq!(total(vec![gaze(1), gaze(2)]), 60.0);
        let on_minion = |m: Modifier| Modifier { tags: m.tags.into_iter().chain([ModTag::MinionSide]).collect(), ..m }.settle(&ctx).unwrap();
        assert_eq!(total(vec![on_minion(gaze(1)), on_minion(gaze(1))]), 30.0);
    }

    #[test]
    fn one_skill_list_rounds_repeat_bonus_with_supports() {
        let mut interner = StatInterner::new();
        let damage = interner.intern("Damage");
        let mut db = ModDb::with_stat_capacity(interner.len());
        db.add(Modifier::new(damage, ModType::More, 19.0).with_source(410_000));
        db.add(Modifier::new(damage, ModType::More, -20.0).with_source(410_001));

        let more = |db: &ModDb| db.overlay(&[]).more_with(damage, &EvalContext::default(), 1.33, 1.0, &mut NoopBreakdown);
        assert!((more(&db) - 0.95 * 1.33).abs() < 1e-9);
        db.single_skill_list = true;
        assert!((more(&db) - 1.27).abs() < 1e-9);
    }

    #[test]
    fn scores_thousands_of_candidates_in_parallel_without_cloning_base() {
        let mut interner = StatInterner::new();
        let life = interner.intern("Life");
        let mut db = ModDb::with_stat_capacity(interner.len());
        db.add(Modifier::new(life, ModType::Base, 1200.0));
        db.add(Modifier::new(life, ModType::Inc, 150.0));
        db.add(Modifier::new(life, ModType::More, 10.0));

        let ctx = EvalContext::default();
        let scores: Vec<f64> = (0u32..5000)
            .into_par_iter()
            .map_init(Bump::new, |arena, i| {
                arena.reset();
                let cand = arena.alloc([Modifier::new(life, ModType::Inc, (i % 20) as f64)]);
                db.overlay(cand)
                    .calc_value(life, 100.0, &ctx, &mut NoopBreakdown)
            })
            .collect();

        assert_eq!(scores.len(), 5000);
        assert!((scores[10] - (1300.0 * 2.6 * 1.1)).abs() < 1e-9);
    }
}
