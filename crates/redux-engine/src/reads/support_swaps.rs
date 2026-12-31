//! The supports a socket group could take instead of its own, and what each does to the build.

use redux_core::{Build, Gem, Result};
use redux_data::skills::GrantedEffectDef;
use serde_json::{json, Value};

use super::gear_goals::number;
use super::gems::{is_generated, ListedGem};
use super::keystones::Profile;
use super::sidebar::Panel;
use super::{Read, Session};
use crate::ReduxEngine;

const DELIVERIES: [&str; 8] = ["Triggered", "SummonsTotem", "Trapped", "RemoteMined", "Mined", "Brand", "Aura", "HasReservation"];
const DELIVERY: Role = Role { name: "trigger", reason: "changes how the skill is delivered (trigger, totem, trap, mine, brand, or aura)" };

/// What a support is there for when it is not damage.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Role {
    pub name: &'static str,
    pub reason: &'static str,
}

const ROLES: [(Role, &[&str]); 5] = [
    (
        Role { name: "trigger", reason: "enables triggers, totems, traps, mines, brands, curses, or reservations" },
        &[
            "cast on", "cast when", "cast while", "automation", "autoexertion", "blasphemy", "cursed ground", "mark on hit", "hextouch", "spell cascade",
            "unleash", "generosity", "arrogance", "blessing", "manaforged", "impending doom", "battlemage's cry",
        ],
    ),
    (
        Role { name: "coverage", reason: "provides clear coverage (projectiles, chain, fork, pierce, area, or proliferation) not captured by single-target DPS" },
        &[
            "chain", "fork", "pierce", "ricochet", "melee splash", "ancestral call", "multiple projectiles", "multishot", "scattershot",
            "returning projectiles", "magnified area", "magnified effect", "increased area", "proliferation", "wildfire", "bursting plague",
            "astral projection", "volley", "bifurcate",
        ],
    ),
    (
        Role { name: "sustain", reason: "provides resource or recovery sustain (cost reduction, leech, or regeneration)" },
        &[
            "lifetap", "inspiration", "efficiency", "mana leech", "life leech", "blood magic", "cannibalism", "soul thief", "font of mana",
            "font of blood", "font of rage", "life gain on hit", "mana gain on hit", "clarity", "vitality",
        ],
    ),
    (
        Role { name: "defence", reason: "provides defensive or crowd-control utility (fortify, blind, maim, minion survival, or culling)" },
        &[
            "fortify", "blind", "maim", "hinder", "meat shield", "last gasp", "loyalty", "minion life", "elemental army", "knockback",
            "culling strike", "^stun", "on melee stun", "^pin",
        ],
    ),
    (
        Role { name: "uptime", reason: "provides buff duration, cooldown recovery, charge generation, or rarity utility" },
        &[
            "duration", "persistence", "second wind", "cooldown", "ingenuity", "feeding frenzy", "power charge on critical", "profusion",
            "arcane surge", "item rarity", "item quantity",
        ],
    ),
];

fn role_of(effect: &GrantedEffectDef, name: &str) -> Option<Role> {
    if changes_delivery(effect) {
        return Some(DELIVERY);
    }
    let name = name.to_lowercase();
    let is_named = |word: &&str| word.strip_prefix('^').map_or_else(|| name.contains(word), |start| name.starts_with(start));
    ROLES.iter().find(|(_, words)| words.iter().any(|word| is_named(word))).map(|(role, _)| *role)
}

fn changes_delivery(effect: &GrantedEffectDef) -> bool {
    effect.add_skill_types.iter().any(|kind| DELIVERIES.contains(&kind.as_str()))
}

fn without_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('^') {
        out.push_str(&rest[..at]);
        let code = &rest[at + 1..];
        let is_hex = code.starts_with('x') && code.len() >= 7 && code.as_bytes()[1..7].iter().all(u8::is_ascii_hexdigit);
        if is_hex {
            rest = &code[7..];
        } else if code.starts_with(|c: char| c.is_ascii_digit()) {
            rest = &code[1..];
        } else {
            out.push('^');
            rest = code;
        }
    }
    out + rest
}

fn shortened(description: &str) -> String {
    let own = without_colors(description).split_whitespace().collect::<Vec<_>>().join(" ");
    if own.len() <= 220 {
        return own;
    }
    let end = (0..=217).rev().find(|&at| own.is_char_boundary(at)).unwrap_or(0);
    format!("{}...", &own[..end])
}

/// What a caller asks of the skill optimiser.
#[derive(Clone, Debug)]
pub(crate) struct SwapRules {
    pub metric: String,
    pub kinds: String,
    pub levels: String,
    pub least_gain: f64,
    pub keeps_utility: bool,
    pub passes: usize,
    pub top: usize,
    takes_legacy: bool,
    keeps_attributes: bool,
    keeps_sustain: bool,
    most_cost: Option<f64>,
}

impl SwapRules {
    pub fn of(params: &Value) -> Self {
        let text = |name: &str, usual: &str| params[name].as_str().unwrap_or(usual).to_string();
        let count = |name: &str, usual: f64, most: f64| number(&params[name]).unwrap_or(usual).clamp(1.0, most) as usize;
        Self {
            metric: text("metric", "CombinedDPS"),
            kinds: text("supportTypes", "ALL"),
            levels: text("gemLevelMode", "match"),
            least_gain: if params["minGainPct"].is_null() { 1.0 } else { number(&params["minGainPct"]).unwrap_or(0.0) },
            keeps_utility: params["preserveUtility"] == true,
            passes: count("passes", 2.0, 2.0),
            top: count("topK", 5.0, 8.0),
            takes_legacy: params["includeLegacy"] == true,
            keeps_attributes: params["respectAttributes"] != false,
            keeps_sustain: params["keepSustainable"] != false,
            most_cost: number(&params["maxCostIncreasePct"]),
        }
    }

    /// False when a build pays more than the caller allows.
    pub fn allows(&self, own: &Costs, now: &Costs) -> bool {
        if self.keeps_attributes && own.short.iter().zip(now.short).any(|(own, now)| *own > now) {
            return false;
        }
        if self.keeps_sustain && (own.left < 0.0 && own.left < now.left || own.cannot_pay.iter().zip(now.cannot_pay).any(|(own, now)| *own && !now)) {
            return false;
        }
        self.most_cost.is_none_or(|most| {
            let grows = |own: f64, now: f64| now > 0.0 && (own - now) / now * 100.0 > most + 1e-6;
            !grows(own.mana, now.mana) && !grows(own.life, now.life)
        })
    }
}

/// The numbers of a build that a swap is judged by.
#[derive(Clone, Debug, Default)]
pub(crate) struct Costs {
    pub metric: f64,
    pub dps: f64,
    pub full: f64,
    pub ehp: f64,
    pub mana: f64,
    pub life: f64,
    pub reserved: f64,
    unreserved: f64,
    /// The spirit or, in PoE1, the mana that nothing reserves.
    left: f64,
    short: [f64; 3],
    cannot_pay: [bool; 2],
}

impl Costs {
    pub fn shown(&self) -> Value {
        json!({
            "metric": self.metric, "CombinedDPS": self.dps, "FullDPS": self.full, "TotalEHP": self.ehp,
            "ManaCost": self.mana, "LifeCost": self.life, "SpiritReserved": self.reserved, "SpiritUnreserved": self.unreserved,
        })
    }
}

/// A gem of the group that is looked at.
#[derive(Clone, Debug)]
pub(crate) struct Socket {
    /// The place in the group's gems, and the number a caller knows it by.
    pub at: usize,
    pub place: usize,
    pub id: Option<String>,
    pub name: String,
    pub level: u32,
    pub quality: u32,
    pub tags: Option<String>,
    pub description: String,
    pub role: Option<Role>,
    pub changes_delivery: bool,
    /// Why no skill of the group can use it.
    pub dead: Option<String>,
    pub is_swappable: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct GroupLook {
    pub label: String,
    pub skill: Option<String>,
    pub is_on: bool,
    pub counts_in_full_dps: bool,
    pub sockets: Vec<Socket>,
    /// The supports that its main skill could take.
    pub offers: Vec<Offer>,
}

#[derive(Clone, Debug)]
pub(crate) struct Offer {
    pub id: String,
    pub name: String,
    pub is_special: bool,
    pub changes_delivery: bool,
    pub tags: Option<String>,
    pub description: String,
    gem: Gem,
    most_level: u32,
    usual_level: u32,
}

impl Offer {
    pub fn gem(&self, levels: &str, instead_of: Option<&Gem>) -> Gem {
        let (level, quality) = match levels {
            "max" => (self.most_level, 20),
            "default" => (self.usual_level, self.gem.quality),
            _ => (instead_of.map_or(self.most_level, |gem| gem.level).min(self.most_level).max(1), instead_of.map_or(0, |gem| gem.quality).min(20)),
        };
        Gem { level, quality, ..self.gem.clone() }
    }
}

impl Read<'_> {
    fn swap_costs(&self, build: &Build, metric: &str, full: bool) -> Result<Costs> {
        let panel = if full { Panel::new(self, build)? } else { Panel::without_full_dps(self, build)? };
        let own = |name: &str| panel.value(false, name);
        let either = |name: &str| own(name).max(panel.value(true, name));
        let dps = either("CombinedDPS");
        let full = if full { own("FullDPS") } else { 0.0 };
        let metric = match metric {
            "FullDPS" if full > 0.0 => full,
            "TotalDPS" | "AverageDamage" => either(metric),
            "TotalDot" | "BleedDPS" | "IgniteDPS" | "TotalPoisonDPS" | "TotalEHP" => own(metric),
            _ => dps,
        };
        let unreserved = own("SpiritUnreserved");
        Ok(Costs {
            metric,
            dps,
            full,
            ehp: own("TotalEHP"),
            mana: own("ManaCost"),
            life: own("LifeCost"),
            reserved: own("SpiritReserved"),
            unreserved,
            left: if self.is_poe2() { unreserved } else { own("ManaUnreserved") },
            short: [("ReqStr", "Str"), ("ReqDex", "Dex"), ("ReqInt", "Int")].map(|(need, have)| (own(need) - own(have)).max(0.0)),
            cannot_pay: ["ManaCostWarning", "LifeCostWarning"].map(|name| panel.has(false, name)),
        })
    }

    fn is_special(&self, gem: &ListedGem) -> Result<bool> {
        let words = self.gem_book()?.skills.get(&gem.row.effect);
        Ok(if self.is_poe2() {
            words.is_some_and(|own| own.is_lineage)
        } else {
            gem.is_legacy && words.is_some_and(|own| own.plus_version_of.is_some()) || gem.is_exceptional()
        })
    }

    fn described(&self, effect: &str) -> Result<String> {
        let texts = &self.engine.words().skill_texts()?.skills;
        Ok(texts.get(effect).and_then(|own| own.description.as_deref()).map(shortened).unwrap_or_default())
    }

    fn look(&self, build: &Build, index: usize, rules: &SwapRules, never_crits: bool, with_offers: bool) -> Result<Option<GroupLook>> {
        let groups = self.groups(build)?;
        let Some(shown) = groups.list.get(index) else { return Ok(None) };
        let (game, skills) = (self.game(), self.engine.skills());
        let mut sockets = Vec::with_capacity(shown.gems.len());
        for (place, (at, gem, own)) in shown.gems.iter().enumerate() {
            let support = own.effect.filter(|effect| effect.support);
            let dead = match (support, own.listed) {
                (Some(effect), Some(listed)) => shown.dead_reason(self, listed, effect, false)?,
                _ => None,
            };
            sockets.push(Socket {
                at: *at,
                place: place + 1,
                id: own.listed.map(|listed| listed.id.clone()).or_else(|| Some(gem.gem_id.clone()).filter(|id| !id.is_empty())),
                name: own.name.clone(),
                level: gem.level,
                quality: gem.quality,
                tags: own.listed.and_then(|listed| listed.row.tag_text.clone()),
                description: own.listed.map_or(Ok(String::new()), |listed| self.described(&listed.row.effect))?,
                role: support.filter(|_| dead.is_none()).and_then(|effect| role_of(effect, &own.name)),
                changes_delivery: support.is_some_and(changes_delivery),
                dead,
                is_swappable: gem.enabled && support.is_some() && own.listed.is_some() && !is_generated(shown.group, place),
            });
        }
        let skill = shown.skills.get(shown.group.main_active_skill.max(1) as usize - 1);
        let mut offers = Vec::new();
        for gem in self.gem_book()?.gems.values().filter(|gem| with_offers && gem.is_support && (rules.takes_legacy || !gem.is_legacy)) {
            let Some((effect, skill)) = gem.effect(self).filter(|own| !own.hidden).zip(skill) else { continue };
            let is_special = self.is_special(gem)?;
            let is_kind = match rules.kinds.as_str() {
                "ALL" => true,
                "NORMAL" => !is_special,
                "LINEAGE" | "EXCEPTIONAL" => is_special,
                _ => false,
            };
            let too_high = gem.needed_level(self).is_some_and(|needed| needed > build.level);
            let never_works = never_crits && gem.row.name.to_lowercase().contains("critical");
            let is_gem = self.is_poe2() || shown.group.source.is_none() || skill.gem > 0;
            if !is_kind || too_high || never_works || !is_gem && effect.support_gems_only || !skill.accepts(game, skills, effect, false) {
                continue;
            }
            let own = self.new_gem(gem);
            offers.push(Offer {
                id: gem.id.clone(),
                name: gem.row.name.clone(),
                is_special,
                changes_delivery: changes_delivery(effect),
                tags: gem.row.tag_text.clone(),
                description: self.described(&gem.row.effect)?,
                most_level: gem.max_level,
                usual_level: own.level,
                gem: own,
            });
        }
        let name = skill.map(|skill| self.skill_name(skill));
        Ok(Some(GroupLook { label: shown.display_label(), skill: name, is_on: shown.group.enabled, counts_in_full_dps: shown.group.include_in_full_dps, sockets, offers }))
    }

    /// The offers that can sit in a socket next to the other gems of the build.
    fn fitting(&self, build: &Build, index: usize, socket: &Socket, offers: &[Offer]) -> Result<Vec<usize>> {
        let book = self.gem_book()?;
        let skills = self.engine.skills();
        let groups = self.groups(build)?;
        let plus_of = |effect: &str| book.skills.get(effect).and_then(|own| own.plus_version_of.as_deref());
        let others: Vec<&ListedGem> = groups.list[index].gems.iter().filter(|(at, gem, _)| *at != socket.at && gem.enabled).filter_map(|(_, _, own)| own.listed).collect();
        let on_elsewhere = groups.list.iter().filter(|shown| shown.group.enabled);
        let lineage: Vec<&str> = on_elsewhere
            .flat_map(|shown| shown.gems.iter().map(move |gem| (shown.index, gem)))
            .filter(|(group, (at, gem, _))| gem.enabled && !(*group == index && *at == socket.at))
            .filter_map(|(_, (_, _, own))| own.listed)
            .filter(|gem| self.is_poe2() && book.skills.get(&gem.row.effect).is_some_and(|own| own.is_lineage))
            .map(|gem| gem.id.as_str())
            .collect();
        let families = |effect: &str| skills.effects.get(effect).map_or(&[][..], |own| &own.gem_families);
        let clashes = |offer: &Offer| {
            let effect = offer.gem.skill_id.as_str();
            others.iter().any(|other| {
                let own = other.row.effect.as_str();
                other.id == offer.id || own == effect || plus_of(effect) == Some(own) || plus_of(own) == Some(effect) || families(effect).iter().any(|family| families(own).contains(family))
            })
        };
        let fits = |offer: &Offer| {
            socket.id.as_deref() != Some(&offer.id) && (socket.changes_delivery || !offer.changes_delivery) && !lineage.contains(&offer.id.as_str()) && !clashes(offer)
        };
        Ok(offers.iter().enumerate().filter(|(_, offer)| fits(offer)).map(|(at, _)| at).collect())
    }
}

/// Skill reads on a build that is not the open one.
#[derive(Clone, Copy)]
pub(crate) struct SwapReads<'a> {
    pub engine: &'a ReduxEngine,
    pub session: &'a Session,
}

impl SwapReads<'_> {
    fn read<'b>(&'b self, build: &'b Build) -> Read<'b> {
        Read { engine: self.engine, build, session: self.session, method: "skill_opt_step", params: &Value::Null }
    }

    pub fn costs(&self, build: &Build, metric: &str, full: bool) -> Result<Costs> {
        self.read(build).swap_costs(build, metric, full)
    }

    pub fn look(&self, build: &Build, index: usize, rules: &SwapRules, never_crits: bool, with_offers: bool) -> Result<Option<GroupLook>> {
        self.read(build).look(build, index, rules, never_crits, with_offers)
    }

    pub fn fitting(&self, build: &Build, index: usize, socket: &Socket, offers: &[Offer]) -> Result<Vec<usize>> {
        self.read(build).fitting(build, index, socket, offers)
    }

    pub fn never_crits(&self, build: &Build) -> Result<bool> {
        let read = self.read(build);
        Ok(Profile::of(&read, build, &Panel::new(&read, build)?, &read.groups(build)?)?.never_crit)
    }

    pub fn with_gem(&self, build: &Build, index: usize, at: usize, gem: Gem) -> Build {
        super::damage::changed(build, index, |group| group.gems[at] = gem)
    }
}
