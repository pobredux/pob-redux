use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::{
    KeywordFlags, ModFlags, ModTag, ModType, Modifier, StatId, StatInterner, WellKnownConds,
    WellKnownStats,
};

#[derive(Clone, Copy, Debug)]
pub enum ValueRef {
    Arg(usize),
    NegArg(usize),
    Const(f64),
}

#[derive(Clone, Debug)]
pub struct ModTemplate {
    pub stat: StatId,
    pub ty: ModType,
    pub value: ValueRef,
    pub flags: ModFlags,
    pub keyword_flags: KeywordFlags,
}

#[derive(Clone, Debug)]
pub struct ParseResult {
    pub mods: SmallVec<[Modifier; 4]>,
    pub recognized: bool,
}

pub struct ModParser {
    pub stats: WellKnownStats,
    pub conds: WellKnownConds,
    templates: FxHashMap<String, SmallVec<[ModTemplate; 3]>>,
}

impl ModParser {
    pub fn new(interner: &mut StatInterner) -> Self {
        let stats = WellKnownStats::intern(interner);
        let conds = WellKnownConds::new();
        let mut p = Self {
            stats,
            conds,
            templates: FxHashMap::default(),
        };
        p.register_builtin_rules();
        p
    }

    pub fn register_one(&mut self, pattern: &str, tmpl: ModTemplate) {
        self.templates
            .entry(pattern.to_ascii_lowercase())
            .or_default()
            .push(tmpl);
    }

    pub fn register_many(&mut self, pattern: &str, tmpls: &[ModTemplate]) {
        let entry = self
            .templates
            .entry(pattern.to_ascii_lowercase())
            .or_default();
        for t in tmpls {
            entry.push(t.clone());
        }
    }

    pub fn parse_line(&self, raw: &str, source_id: u32) -> ParseResult {
        let cleaned = raw.trim().trim_end_matches('.');
        if cleaned.is_empty() {
            return ParseResult {
                mods: SmallVec::new(),
                recognized: false,
            };
        }
        let lower = cleaned.to_ascii_lowercase();
        let (body, extra_flags, extra_kw, extra_tags) = self.peel_clauses(&lower);
        let (norm, nums) = normalize_numbers(body);

        if let Some(tmpls) = self.templates.get(&norm) {
            let mut mods = SmallVec::new();
            for t in tmpls {
                let val = match t.value {
                    ValueRef::Arg(i) => match nums.get(i).copied() {
                        Some(v) => v,
                        None => continue,
                    },
                    ValueRef::NegArg(i) => match nums.get(i).copied() {
                        Some(v) => -v,
                        None => continue,
                    },
                    ValueRef::Const(v) => v,
                };
                let mut m = Modifier::new(t.stat, t.ty, val)
                    .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                    .with_source(source_id);
                for &tag in &extra_tags {
                    m = m.with_tag(tag);
                }
                mods.push(m);
            }
            if !mods.is_empty() {
                return ParseResult {
                    mods,
                    recognized: true,
                };
            }
        }

        // Handle "reduced" / "less" symmetrically by flipping sign and matching "increased" / "more".
        if norm.contains(" reduced ") {
            let flipped = norm.replace(" reduced ", " increased ");
            if let Some(tmpls) = self.templates.get(&flipped) {
                let mut mods = SmallVec::new();
                for t in tmpls {
                    let val = match t.value {
                        ValueRef::Arg(i) => match nums.get(i).copied() {
                            Some(v) => -v,
                            None => continue,
                        },
                        ValueRef::NegArg(i) => match nums.get(i).copied() {
                            Some(v) => v,
                            None => continue,
                        },
                        ValueRef::Const(v) => -v,
                    };
                    let mut m = Modifier::new(t.stat, t.ty, val)
                        .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                        .with_source(source_id);
                    for &tag in &extra_tags {
                        m = m.with_tag(tag);
                    }
                    mods.push(m);
                }
                if !mods.is_empty() {
                    return ParseResult {
                        mods,
                        recognized: true,
                    };
                }
            }
        }
        if norm.contains(" less ") {
            let flipped = norm.replace(" less ", " more ");
            if let Some(tmpls) = self.templates.get(&flipped) {
                let mut mods = SmallVec::new();
                for t in tmpls {
                    let val = match t.value {
                        ValueRef::Arg(i) => match nums.get(i).copied() {
                            Some(v) => -v,
                            None => continue,
                        },
                        ValueRef::NegArg(i) => match nums.get(i).copied() {
                            Some(v) => v,
                            None => continue,
                        },
                        ValueRef::Const(v) => -v,
                    };
                    let mut m = Modifier::new(t.stat, t.ty, val)
                        .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                        .with_source(source_id);
                    for &tag in &extra_tags {
                        m = m.with_tag(tag);
                    }
                    mods.push(m);
                }
                if !mods.is_empty() {
                    return ParseResult {
                        mods,
                        recognized: true,
                    };
                }
            }
        }

        ParseResult {
            mods: SmallVec::new(),
            recognized: false,
        }
    }

    fn peel_clauses<'a>(
        &self,
        mut text: &'a str,
    ) -> (&'a str, ModFlags, KeywordFlags, SmallVec<[ModTag; 2]>) {
        let mut flags = ModFlags::empty();
        let mut kw = KeywordFlags::empty();
        let mut tags = SmallVec::new();

        let cond_suffixes: &[(&str, crate::CondId, bool)] = &[
            (" if you've killed recently", self.conds.killed_recently, false),
            (" if you have killed recently", self.conds.killed_recently, false),
            (" if you've dealt a critical strike recently", self.conds.crit_recently, false),
            (" if you have dealt a critical strike recently", self.conds.crit_recently, false),
            (" if you've crit recently", self.conds.crit_recently, false),
            (" if you've been hit recently", self.conds.been_hit_recently, false),
            (" if you haven't been hit recently", self.conds.been_hit_recently, true),
            (" while on full life", self.conds.full_life, false),
            (" while on low life", self.conds.low_life, false),
            (" while on full energy shield", self.conds.full_es, false),
            (" while on low energy shield", self.conds.low_es, false),
            (" while moving", self.conds.moving, false),
            (" while stationary", self.conds.stationary, false),
            (" while leeching", self.conds.leeching, false),
            (" while fortified", self.conds.fortified, false),
            (" against bleeding enemies", self.conds.enemy_bleeding, false),
            (" against ignited enemies", self.conds.enemy_ignited, false),
            (" against chilled enemies", self.conds.enemy_chilled, false),
            (" against frozen enemies", self.conds.enemy_frozen, false),
            (" against shocked enemies", self.conds.enemy_shocked, false),
            (" against poisoned enemies", self.conds.enemy_poisoned, false),
            (" with hits against enemies that are on low life", self.conds.enemy_low_life, false),
            (" against enemies that are on full life", self.conds.enemy_full_life, false),
            (" while you have onslaught", self.conds.onslaught, false),
        ];

        let flag_prefixes: &[(&str, ModFlags, KeywordFlags)] = &[
            ("attack skills deal ", ModFlags::ATTACK, KeywordFlags::empty()),
            ("spell skills deal ", ModFlags::SPELL, KeywordFlags::empty()),
            ("attacks with two handed melee weapons deal ", ModFlags::ATTACK | ModFlags::TWO_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            ("attacks with one handed melee weapons deal ", ModFlags::ATTACK | ModFlags::ONE_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            ("attacks with melee weapons deal ", ModFlags::ATTACK | ModFlags::MELEE, KeywordFlags::empty()),
            ("mace or sceptre attacks deal ", ModFlags::ATTACK | ModFlags::MACE, KeywordFlags::empty()),
            ("axe attacks deal ", ModFlags::ATTACK | ModFlags::AXE, KeywordFlags::empty()),
            ("sword attacks deal ", ModFlags::ATTACK | ModFlags::SWORD, KeywordFlags::empty()),
            ("claw attacks deal ", ModFlags::ATTACK | ModFlags::CLAW, KeywordFlags::empty()),
            ("dagger attacks deal ", ModFlags::ATTACK | ModFlags::DAGGER, KeywordFlags::empty()),
            ("staff attacks deal ", ModFlags::ATTACK | ModFlags::STAFF, KeywordFlags::empty()),
            ("bow attacks deal ", ModFlags::ATTACK | ModFlags::BOW, KeywordFlags::empty()),
            ("empowered attacks deal ", ModFlags::ATTACK, KeywordFlags::empty()),
            ("attacks have ", ModFlags::ATTACK, KeywordFlags::empty()),
            ("spells have ", ModFlags::SPELL, KeywordFlags::empty()),
        ];

        let flag_suffixes: &[(&str, ModFlags, KeywordFlags)] = &[
            (" while dual wielding or holding a shield", ModFlags::DUAL_WIELD | ModFlags::SHIELD, KeywordFlags::empty()),
            (" with attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" of attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" to attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" for attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" with attack skills", ModFlags::ATTACK, KeywordFlags::empty()),
            (" with spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" to spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" for spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" with spell skills", ModFlags::SPELL, KeywordFlags::empty()),
            (" of aura skills", ModFlags::empty(), KeywordFlags::AURA),
            (" with hits", ModFlags::HIT, KeywordFlags::empty()),
            (" with hits and ailments", ModFlags::HIT | ModFlags::AILMENT, KeywordFlags::empty()),
            (" with ailments", ModFlags::AILMENT, KeywordFlags::empty()),
            (" with bows", ModFlags::BOW, KeywordFlags::empty()),
            (" with bow skills", ModFlags::BOW, KeywordFlags::empty()),
            (" with axes", ModFlags::AXE, KeywordFlags::empty()),
            (" with swords", ModFlags::SWORD, KeywordFlags::empty()),
            (" with maces", ModFlags::MACE, KeywordFlags::empty()),
            (" with maces or sceptres", ModFlags::MACE, KeywordFlags::empty()),
            (" with staves", ModFlags::STAFF, KeywordFlags::empty()),
            (" with wands", ModFlags::WAND, KeywordFlags::empty()),
            (" with daggers", ModFlags::DAGGER, KeywordFlags::empty()),
            (" with claws", ModFlags::CLAW, KeywordFlags::empty()),
            (" with crossbows", ModFlags::CROSSBOW, KeywordFlags::empty()),
            (" with spears", ModFlags::SPEAR, KeywordFlags::empty()),
            (" with quarterstaves", ModFlags::QUARTERSTAFF, KeywordFlags::empty()),
            (" with flails", ModFlags::FLAIL, KeywordFlags::empty()),
            (" with two handed melee weapons", ModFlags::TWO_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            (" with two handed weapons", ModFlags::TWO_HAND, KeywordFlags::empty()),
            (" with one handed melee weapons", ModFlags::ONE_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            (" with one handed weapons", ModFlags::ONE_HAND, KeywordFlags::empty()),
            (" with melee weapons", ModFlags::MELEE, KeywordFlags::empty()),
            (" while holding a shield", ModFlags::SHIELD, KeywordFlags::empty()),
            (" while dual wielding", ModFlags::DUAL_WIELD, KeywordFlags::empty()),
            (" with fire skills", ModFlags::empty(), KeywordFlags::FIRE),
            (" with cold skills", ModFlags::empty(), KeywordFlags::COLD),
            (" with lightning skills", ModFlags::empty(), KeywordFlags::LIGHTNING),
            (" with chaos skills", ModFlags::empty(), KeywordFlags::CHAOS),
            (" with physical skills", ModFlags::empty(), KeywordFlags::PHYSICAL),
        ];

        loop {
            let mut changed = false;
            for &(pre, f, k) in flag_prefixes {
                if let Some(rest) = text.strip_prefix(pre) {
                    text = rest.trim_start();
                    flags |= f;
                    kw |= k;
                    changed = true;
                }
            }
            for &(suf, id, neg) in cond_suffixes {
                if let Some(rest) = text.strip_suffix(suf) {
                    text = rest.trim_end();
                    tags.push(ModTag::Condition { id, neg });
                    changed = true;
                }
            }
            for &(suf, f, k) in flag_suffixes {
                if let Some(rest) = text.strip_suffix(suf) {
                    text = rest.trim_end();
                    flags |= f;
                    kw |= k;
                    changed = true;
                }
            }
            if let Some(idx) = text.rfind(" per ") {
                let tail = &text[idx + 5..];
                let parsed = parse_per_stat(tail, &self.stats);
                if let Some(tag) = parsed {
                    text = text[..idx].trim_end();
                    tags.push(tag);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        (text, flags, kw, tags)
    }

    fn register_builtin_rules(&mut self) {
        let s = self.stats;
        let m = |stat: StatId, ty: ModType, value: ValueRef| ModTemplate {
            stat,
            ty,
            value,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
        };
        let mf = |stat: StatId, ty: ModType, value: ValueRef, flags: ModFlags| ModTemplate {
            stat,
            ty,
            value,
            flags,
            keyword_flags: KeywordFlags::empty(),
        };
        let arg0 = ValueRef::Arg(0);
        let arg1 = ValueRef::Arg(1);

        self.register_one("# to strength", m(s.str_stat, ModType::Base, arg0));
        self.register_one("# to dexterity", m(s.dex_stat, ModType::Base, arg0));
        self.register_one("# to intelligence", m(s.int_stat, ModType::Base, arg0));
        self.register_many(
            "# to strength and dexterity",
            &[m(s.str_stat, ModType::Base, arg0), m(s.dex_stat, ModType::Base, arg0)],
        );
        self.register_many(
            "# to strength and intelligence",
            &[m(s.str_stat, ModType::Base, arg0), m(s.int_stat, ModType::Base, arg0)],
        );
        self.register_many(
            "# to dexterity and intelligence",
            &[m(s.dex_stat, ModType::Base, arg0), m(s.int_stat, ModType::Base, arg0)],
        );
        self.register_many(
            "# to all attributes",
            &[
                m(s.str_stat, ModType::Base, arg0),
                m(s.dex_stat, ModType::Base, arg0),
                m(s.int_stat, ModType::Base, arg0),
            ],
        );
        self.register_many(
            "# to any attribute",
            &[m(s.str_stat, ModType::Base, arg0)],
        );
        self.register_one("#% increased strength", m(s.str_stat, ModType::Inc, arg0));
        self.register_one("#% increased dexterity", m(s.dex_stat, ModType::Inc, arg0));
        self.register_one("#% increased intelligence", m(s.int_stat, ModType::Inc, arg0));
        self.register_many(
            "#% increased attributes",
            &[
                m(s.str_stat, ModType::Inc, arg0),
                m(s.dex_stat, ModType::Inc, arg0),
                m(s.int_stat, ModType::Inc, arg0),
            ],
        );

        self.register_one("# to maximum life", m(s.life, ModType::Base, arg0));
        self.register_one("#% increased maximum life", m(s.life, ModType::Inc, arg0));
        self.register_one("#% more maximum life", m(s.life, ModType::More, arg0));
        self.register_one("# to maximum mana", m(s.mana, ModType::Base, arg0));
        self.register_one("#% increased maximum mana", m(s.mana, ModType::Inc, arg0));
        self.register_one("#% more maximum mana", m(s.mana, ModType::More, arg0));
        self.register_one("# to maximum energy shield", m(s.energy_shield, ModType::Base, arg0));
        self.register_one("#% increased maximum energy shield", m(s.energy_shield, ModType::Inc, arg0));
        self.register_one("#% increased energy shield", m(s.energy_shield, ModType::Inc, arg0));
        self.register_one("#% more maximum energy shield", m(s.energy_shield, ModType::More, arg0));
        self.register_one("# to spirit", m(s.spirit, ModType::Base, arg0));
        self.register_one("#% increased spirit", m(s.spirit, ModType::Inc, arg0));
        self.register_one("# to ward", m(s.ward, ModType::Base, arg0));
        self.register_one("#% increased ward", m(s.ward, ModType::Inc, arg0));

        self.register_one("regenerate # life per second", m(s.life_regen, ModType::Base, arg0));
        self.register_one("regenerate #% of life per second", m(s.life_regen_pct, ModType::Base, arg0));
        self.register_one("#% increased life regeneration rate", m(s.life_regen, ModType::Inc, arg0));
        self.register_one("regenerate # mana per second", m(s.mana_regen, ModType::Base, arg0));
        self.register_one("regenerate #% of mana per second", m(s.mana_regen_pct, ModType::Base, arg0));
        self.register_one("#% increased mana regeneration rate", m(s.mana_regen, ModType::Inc, arg0));
        self.register_one("regenerate #% of energy shield per second", m(s.es_regen_pct, ModType::Base, arg0));
        self.register_one("#% faster start of energy shield recharge", m(s.es_recharge_faster, ModType::Inc, arg0));
        self.register_one("#% increased energy shield recharge rate", m(s.es_recharge_rate, ModType::Inc, arg0));

        self.register_one("# to armour", m(s.armour, ModType::Base, arg0));
        self.register_one("#% increased armour", m(s.armour, ModType::Inc, arg0));
        self.register_one("#% more armour", m(s.armour, ModType::More, arg0));
        self.register_one("# to evasion rating", m(s.evasion, ModType::Base, arg0));
        self.register_one("#% increased evasion rating", m(s.evasion, ModType::Inc, arg0));
        self.register_one("#% increased evasion", m(s.evasion, ModType::Inc, arg0));
        self.register_one("#% more evasion rating", m(s.evasion, ModType::More, arg0));
        self.register_many(
            "#% increased armour and evasion rating",
            &[m(s.armour, ModType::Inc, arg0), m(s.evasion, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased armour and evasion",
            &[m(s.armour, ModType::Inc, arg0), m(s.evasion, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased evasion rating and armour",
            &[m(s.evasion, ModType::Inc, arg0), m(s.armour, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased armour and energy shield",
            &[m(s.armour, ModType::Inc, arg0), m(s.energy_shield, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased evasion and energy shield",
            &[m(s.evasion, ModType::Inc, arg0), m(s.energy_shield, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased evasion rating and energy shield",
            &[m(s.evasion, ModType::Inc, arg0), m(s.energy_shield, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased global defences",
            &[
                m(s.armour, ModType::Inc, arg0),
                m(s.evasion, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
            ],
        );
        self.register_one("# to deflection rating", m(s.deflection, ModType::Base, arg0));
        self.register_one("#% increased deflection rating", m(s.deflection, ModType::Inc, arg0));
        self.register_one(
            "gain deflection rating equal to #% of evasion rating",
            m(s.deflection_from_evasion_pct, ModType::Base, arg0),
        );
        self.register_one(
            "#% of armour also applies to elemental damage",
            m(s.armour_applies_to_ele_pct, ModType::Base, arg0),
        );
        self.register_one("#% chance to block attack damage", m(s.block_chance, ModType::Base, arg0));
        self.register_one("#% chance to block", m(s.block_chance, ModType::Base, arg0));
        self.register_one("#% increased block chance", m(s.block_chance, ModType::Inc, arg0));
        self.register_one("#% chance to block spell damage", m(s.spell_block_chance, ModType::Base, arg0));
        self.register_one("#% chance to suppress spell damage", m(s.spell_suppression, ModType::Base, arg0));
        self.register_one("#% additional physical damage reduction", m(s.phys_damage_reduction, ModType::Base, arg0));
        self.register_one("#% increased movement speed", m(s.movement_speed, ModType::Inc, arg0));

        self.register_one("#% to fire resistance", m(s.fire_resist, ModType::Base, arg0));
        self.register_one("#% to cold resistance", m(s.cold_resist, ModType::Base, arg0));
        self.register_one("#% to lightning resistance", m(s.lightning_resist, ModType::Base, arg0));
        self.register_one("#% to chaos resistance", m(s.chaos_resist, ModType::Base, arg0));
        self.register_many(
            "#% to fire and cold resistances",
            &[m(s.fire_resist, ModType::Base, arg0), m(s.cold_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to fire and lightning resistances",
            &[m(s.fire_resist, ModType::Base, arg0), m(s.lightning_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to cold and lightning resistances",
            &[m(s.cold_resist, ModType::Base, arg0), m(s.lightning_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to all elemental resistances",
            &[
                m(s.fire_resist, ModType::Base, arg0),
                m(s.cold_resist, ModType::Base, arg0),
                m(s.lightning_resist, ModType::Base, arg0),
            ],
        );
        self.register_one("#% to maximum fire resistance", m(s.fire_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum cold resistance", m(s.cold_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum lightning resistance", m(s.lightning_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum chaos resistance", m(s.chaos_resist_max, ModType::Base, arg0));
        self.register_many(
            "#% to all maximum elemental resistances",
            &[
                m(s.fire_resist_max, ModType::Base, arg0),
                m(s.cold_resist_max, ModType::Base, arg0),
                m(s.lightning_resist_max, ModType::Base, arg0),
            ],
        );

        self.register_one("#% increased damage", m(s.damage, ModType::Inc, arg0));
        self.register_one("#% more damage", m(s.damage, ModType::More, arg0));
        self.register_one("#% increased attack damage", mf(s.damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% more attack damage", mf(s.damage, ModType::More, arg0, ModFlags::ATTACK));
        self.register_one("#% increased spell damage", mf(s.damage, ModType::Inc, arg0, ModFlags::SPELL));
        self.register_one("#% more spell damage", mf(s.damage, ModType::More, arg0, ModFlags::SPELL));
        self.register_one("#% increased melee damage", mf(s.damage, ModType::Inc, arg0, ModFlags::MELEE));
        self.register_one("#% increased projectile damage", mf(s.damage, ModType::Inc, arg0, ModFlags::PROJECTILE));
        self.register_one("#% increased area damage", mf(s.damage, ModType::Inc, arg0, ModFlags::AREA));
        self.register_one("#% increased attack area damage", mf(s.damage, ModType::Inc, arg0, ModFlags::ATTACK | ModFlags::AREA));
        self.register_one("#% increased damage over time", mf(s.damage, ModType::Inc, arg0, ModFlags::DOT));
        self.register_one("#% to damage over time multiplier", m(s.dot_multiplier, ModType::Base, arg0));
        self.register_one("#% increased totem damage", m(s.totem_damage, ModType::Inc, arg0));
        self.register_one("#% increased totem life", m(s.totem_life, ModType::Inc, arg0));
        self.register_one("#% increased trap damage", m(s.trap_damage, ModType::Inc, arg0));
        self.register_one("#% increased mine damage", m(s.mine_damage, ModType::Inc, arg0));
        self.register_one("#% increased skill speed", mf(s.speed, ModType::Inc, arg0, ModFlags::ATTACK | ModFlags::CAST));
        self.register_one("#% increased spell critical strike chance", mf(s.crit_chance, ModType::Inc, arg0, ModFlags::SPELL));
        self.register_one("#% increased critical spell damage bonus", mf(s.crit_multiplier, ModType::Base, arg0, ModFlags::SPELL));
        self.register_one("#% increased presence area of effect", m(s.presence_aoe, ModType::Inc, arg0));
        self.register_one("#% increased projectile speed", m(s.projectile_speed, ModType::Inc, arg0));
        self.register_one("#% increased life recovery from flasks", m(s.flask_life_recovery, ModType::Inc, arg0));
        self.register_one("#% increased mana recovery from flasks", m(s.flask_mana_recovery, ModType::Inc, arg0));
        self.register_one("#% increased flask charges gained", m(s.flask_charges_gained, ModType::Inc, arg0));
        self.register_one("#% increased life flask charges gained", m(s.flask_charges_gained, ModType::Inc, arg0));
        self.register_one("#% increased flask effect duration", m(s.flask_duration, ModType::Inc, arg0));
        self.register_one("flasks applied to you have #% increased effect", m(s.flask_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of non-curse auras from your skills", m(s.aura_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of your curses", m(s.curse_effect, ModType::Inc, arg0));
        self.register_one("#% of damage taken recouped as life", m(s.life_recoup, ModType::Base, arg0));
        self.register_one("#% increased amount of life leeched", m(s.life_leech, ModType::Inc, arg0));
        self.register_one("#% of attack damage leeched as life", mf(s.life_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("#% increased flammability magnitude", m(s.ailment_magnitude, ModType::Inc, arg0));
        self.register_one("#% increased ignite magnitude", m(s.ailment_magnitude, ModType::Inc, arg0));
        self.register_one("#% increased magnitude of poison you inflict", m(s.ailment_magnitude, ModType::Inc, arg0));
        self.register_one("#% increased magnitude of shock you inflict", m(s.ailment_magnitude, ModType::Inc, arg0));
        self.register_one("#% increased chance to inflict ailments", m(s.ailment_chance, ModType::Inc, arg0));
        self.register_one("#% increased bleeding duration", m(s.ailment_duration, ModType::Inc, arg0));
        self.register_one("#% increased poison duration", m(s.ailment_duration, ModType::Inc, arg0));
        self.register_one("#% increased elemental ailment threshold", m(s.ailment_threshold, ModType::Inc, arg0));
        self.register_one("break #% increased armour", m(s.armour_break, ModType::Inc, arg0));
        self.register_one("#% chance to cause bleeding", m(s.bleed_chance, ModType::Base, arg0));
        self.register_one("#% chance to impale enemies on hit", m(s.impale_chance, ModType::Base, arg0));
        self.register_one("#% reduced slowing potency of debuffs on you", m(s.slow_potency_reduced, ModType::Base, arg0));
        self.register_one("#% increased cost efficiency", m(s.cost_efficiency, ModType::Inc, arg0));
        self.register_one("companions deal #% increased damage", m(s.minion_damage, ModType::Inc, arg0));
        self.register_one("companions have #% increased maximum life", m(s.minion_life, ModType::Inc, arg0));
        self.register_one("#% increased physical damage", m(s.phys_damage, ModType::Inc, arg0));
        self.register_one("#% more physical damage", m(s.phys_damage, ModType::More, arg0));
        self.register_one("#% increased fire damage", m(s.fire_damage, ModType::Inc, arg0));
        self.register_one("#% more fire damage", m(s.fire_damage, ModType::More, arg0));
        self.register_one("#% increased cold damage", m(s.cold_damage, ModType::Inc, arg0));
        self.register_one("#% more cold damage", m(s.cold_damage, ModType::More, arg0));
        self.register_one("#% increased lightning damage", m(s.lightning_damage, ModType::Inc, arg0));
        self.register_one("#% more lightning damage", m(s.lightning_damage, ModType::More, arg0));
        self.register_one("#% increased chaos damage", m(s.chaos_damage, ModType::Inc, arg0));
        self.register_one("#% more chaos damage", m(s.chaos_damage, ModType::More, arg0));
        self.register_one("#% increased elemental damage", m(s.elemental_damage, ModType::Inc, arg0));
        self.register_one("#% more elemental damage", m(s.elemental_damage, ModType::More, arg0));

        self.register_many(
            "adds # to # physical damage",
            &[m(s.phys_min, ModType::Base, arg0), m(s.phys_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # fire damage",
            &[m(s.fire_min, ModType::Base, arg0), m(s.fire_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # cold damage",
            &[m(s.cold_min, ModType::Base, arg0), m(s.cold_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # lightning damage",
            &[m(s.lightning_min, ModType::Base, arg0), m(s.lightning_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # chaos damage",
            &[m(s.chaos_min, ModType::Base, arg0), m(s.chaos_max, ModType::Base, arg1)],
        );

        self.register_one("#% of physical damage converted to fire damage", m(s.phys_to_fire, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to cold damage", m(s.phys_to_cold, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to lightning damage", m(s.phys_to_lightning, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to chaos damage", m(s.phys_to_chaos, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra fire damage", m(s.phys_as_extra_fire, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra cold damage", m(s.phys_as_extra_cold, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra lightning damage", m(s.phys_as_extra_lightning, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra chaos damage", m(s.phys_as_extra_chaos, ModType::Base, arg0));

        self.register_one("#% increased attack speed", mf(s.speed, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% more attack speed", mf(s.speed, ModType::More, arg0, ModFlags::ATTACK));
        self.register_one("#% increased cast speed", mf(s.speed, ModType::Inc, arg0, ModFlags::CAST));
        self.register_one("#% more cast speed", mf(s.speed, ModType::More, arg0, ModFlags::CAST));
        self.register_many(
            "#% increased attack and cast speed",
            &[
                mf(s.speed, ModType::Inc, arg0, ModFlags::ATTACK),
                mf(s.speed, ModType::Inc, arg0, ModFlags::CAST),
            ],
        );
        self.register_one("# to accuracy rating", m(s.accuracy, ModType::Base, arg0));
        self.register_one("#% increased accuracy rating", m(s.accuracy, ModType::Inc, arg0));
        self.register_one("#% increased critical strike chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% increased critical hit chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% increased global critical strike chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% to critical strike multiplier", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one("#% to global critical strike multiplier", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one("#% increased critical damage bonus", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one("damage penetrates #% fire resistance", m(s.fire_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% cold resistance", m(s.cold_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% lightning resistance", m(s.lightning_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% chaos resistance", m(s.chaos_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% elemental resistances", m(s.elemental_penetration, ModType::Base, arg0));

        self.register_one("#% increased area of effect", m(s.area_of_effect, ModType::Inc, arg0));
        self.register_one("#% increased skill effect duration", m(s.duration, ModType::Inc, arg0));
        self.register_one("#% increased cooldown recovery rate", m(s.cooldown_recovery, ModType::Inc, arg0));
        self.register_one("#% increased mana reservation efficiency of skills", m(s.reservation_efficiency, ModType::Inc, arg0));
        self.register_one("#% increased chance to shock", m(s.shock_chance, ModType::Inc, arg0));
        self.register_one("#% chance to shock", m(s.shock_chance, ModType::Base, arg0));
        self.register_one("#% chance to ignite", m(s.ignite_chance, ModType::Base, arg0));
        self.register_one("#% chance to bleed", m(s.bleed_chance, ModType::Base, arg0));
        self.register_one("#% chance to poison on hit", m(s.poison_chance, ModType::Base, arg0));
        self.register_one("#% increased freeze buildup", m(s.freeze_chance, ModType::Inc, arg0));
        self.register_one("#% increased stun buildup", m(s.stun_buildup, ModType::Inc, arg0));
        self.register_one("#% increased stun threshold", m(s.stun_threshold, ModType::Inc, arg0));
        self.register_one("#% of physical attack damage leeched as life", mf(s.life_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("#% of physical attack damage leeched as mana", mf(s.mana_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("# to maximum power charges", m(s.power_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum frenzy charges", m(s.frenzy_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum endurance charges", m(s.endurance_charges_max, ModType::Base, arg0));
        self.register_one("minions deal #% increased damage", m(s.minion_damage, ModType::Inc, arg0));
        self.register_one("minions have #% increased maximum life", m(s.minion_life, ModType::Inc, arg0));
        self.register_one("minions have #% increased attack and cast speed", m(s.minion_speed, ModType::Inc, arg0));
        self.register_one("minions have #% increased attack speed", m(s.minion_speed, ModType::Inc, arg0));
        self.register_one("minions have #% increased critical hit chance", m(s.minion_crit_chance, ModType::Inc, arg0));
        self.register_one("minions have #% increased critical strike chance", m(s.minion_crit_chance, ModType::Inc, arg0));
        self.register_one("minions have #% increased critical damage bonus", m(s.minion_crit_multiplier, ModType::Base, arg0));

        self.register_one("maximum life becomes 1, immune to chaos damage", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("chaos inoculation", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("converts all evasion rating to armour", m(s.iron_reflexes, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("your hits can't be evaded", m(s.resolute_technique, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("never deal critical strikes", m(s.resolute_technique, ModType::Flag, ValueRef::Const(1.0)));
    }
}

fn parse_per_stat(tail: &str, stats: &WellKnownStats) -> Option<ModTag> {
    let mut parts = tail.split_whitespace();
    let div_tok = parts.next()?;
    let div: f64 = div_tok.parse().ok()?;
    let stat_word = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let stat = match stat_word {
        "strength" => stats.str_stat,
        "dexterity" => stats.dex_stat,
        "intelligence" => stats.int_stat,
        _ => return None,
    };
    Some(ModTag::Multiplier {
        stat,
        div,
        limit: None,
    })
}

pub fn normalize_numbers(text: &str) -> (String, SmallVec<[f64; 4]>) {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut nums = SmallVec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        let is_signed_num = (b == b'+' || b == b'-')
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        let is_unsigned_num = b.is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());

        if is_signed_num || is_unsigned_num {
            let start = i;
            if b == b'+' || b == b'-' {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if let Ok(v) = text[start..i].parse::<f64>() {
                nums.push(v);
                out.push('#');
                continue;
            }
            out.push_str(&text[start..i]);
        } else {
            let ch = text[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, nums)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EvalContext, ModDb, NoopBreakdown};

    #[test]
    fn parses_positive_negative_conditional_and_per_stat_mods() {
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        let r1 = parser.parse_line("+45 to maximum Life", 1);
        assert!(r1.recognized);
        assert_eq!(r1.mods[0].value, 45.0);
        assert_eq!(r1.mods[0].ty, ModType::Base);

        let r2 = parser.parse_line("15% reduced Attack Speed", 2);
        assert!(r2.recognized);
        assert_eq!(r2.mods[0].value, -15.0);
        assert!(r2.mods[0].flags.contains(ModFlags::ATTACK));

        let r3 = parser.parse_line("Adds 14 to 25 Physical Damage to Attacks", 3);
        assert!(r3.recognized);
        assert_eq!(r3.mods.len(), 2);
        assert_eq!(r3.mods[0].value, 14.0);
        assert_eq!(r3.mods[1].value, 25.0);
        assert!(r3.mods[0].flags.contains(ModFlags::ATTACK));

        let r4 = parser.parse_line("60% increased Damage with Hits against Enemies that are on Low Life", 4);
        assert!(r4.recognized);
        assert_eq!(r4.mods[0].value, 60.0);
        assert_eq!(r4.mods[0].tags.len(), 1);

        let r5 = parser.parse_line("2% increased Armour per 10 Strength", 5);
        assert!(r5.recognized);
        let mut db = ModDb::with_stat_capacity(interner.len());
        db.extend(r5.mods);
        let mut ctx = EvalContext::default();
        ctx.set_stat_value(parser.stats.str_stat, 250.0);
        let inc = db
            .overlay(&[])
            .sum(ModType::Inc, parser.stats.armour, &ctx, &mut NoopBreakdown);
        assert!((inc - 50.0).abs() < 1e-9);
    }

    #[test]
    fn parses_high_share_of_real_poe2_and_poe1_passive_tree_stats() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        for (label, rel) in [
            ("poe2", "trees/poe2/1_0/tree.json"),
            ("poe1", "src-tauri/resources/pob1/TreeData/3_30/tree.json"),
        ] {
            let path = root.join(rel);
            if !path.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let nodes = v["nodes"].as_object().unwrap();
            let (mut total, mut hit) = (0usize, 0usize);
            for node in nodes.values() {
                if let Some(stats) = node.get("stats").and_then(|s| s.as_array()) {
                    for s in stats {
                        if let Some(line) = s.as_str() {
                            total += 1;
                            if parser.parse_line(line, 0).recognized {
                                hit += 1;
                            }
                        }
                    }
                }
            }
            let pct = (hit as f64 / total.max(1) as f64) * 100.0;
            assert!(
                pct >= 45.0,
                "{label} tree parse coverage too low: {hit}/{total} ({pct:.1}%)"
            );
        }
    }
}
