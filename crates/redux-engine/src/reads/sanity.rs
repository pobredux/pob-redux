//! What looks wrong with the build, worst first.

use std::collections::BTreeSet;

use redux_core::{Build, Item, ItemRarity, Result};
use serde_json::{json, Value};

use super::jewels::{names_of, rarity_of};
use super::keystones::{Profile, ELEMENTS};
use super::progress::expected_ascendancy;
use super::sidebar::Panel;
use super::skills::Groups;
use super::summary::Summary;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("sanity_check", sanity_check)];

const TELEPORTS: &[&str] = &["Flicker Strike", "Flicker Strike of Power", "Lightning Warp", "Bodyswap", "Bodyswap of Sacrifice", "Frostblink of Wintry Blast", "Blink"];
const ATTACKING_TRAVEL: &[&str] = &["Leap Slam", "Leap Slam of Groundbreaking", "Whirling Blades", "Shield Charge"];
const SIX_SOCKETS: &[&str] = &["Bow", "Staff", "Two Handed Axe", "Two Handed Mace", "Two Handed Sword"];
const CHAOS: usize = 3;
const LOW_POOL: f64 = 500.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    High,
    Medium,
    Low,
}
use Severity::{High, Low, Medium};

impl Severity {
    fn name(self) -> &'static str {
        match self {
            High => "high",
            Medium => "medium",
            Low => "low",
        }
    }

    fn by_name(name: &str) -> Option<Self> {
        [High, Medium, Low].into_iter().find(|own| own.name() == name)
    }
}

struct Finding {
    id: String,
    severity: Severity,
    area: &'static str,
    message: String,
    fix: Option<String>,
    tools: &'static [&'static str],
}

struct Check<'a> {
    read: &'a Read<'a>,
    build: &'a Build,
    panel: &'a Panel<'a>,
    groups: &'a Groups<'a>,
    keys: &'a Profile,
    sum: &'a Summary,
    poe2: bool,
    level: i64,
    found: Vec<Finding>,
}

fn joins<'t>(first: &'t str, second: &'t str, poe2: bool) -> &'t str {
    if poe2 { first } else { second }
}

/// How many lines of an item work like a support for the gems in it.
fn acts_as_supports(item: &Item) -> usize {
    let own = item.explicits.iter().map(|line| line.text.to_ascii_lowercase());
    own.filter(|line| {
        line.contains("socketed gems deal") && line.contains("more") || line.contains("socketed gems have +") && line.contains("critical strike chance")
    })
    .count()
}

/// A warning with its numbers left out, so it keeps its name when they change.
fn without_numbers(line: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for letter in line.chars() {
        let is_digit = letter.is_ascii_digit();
        if !is_digit {
            out.push(letter);
        } else if !in_number {
            out.push('#');
        }
        in_number = is_digit;
    }
    out
}

impl<'a> Check<'a> {
    fn add(&mut self, id: impl Into<String>, severity: Severity, area: &'static str, message: impl Into<String>, fix: impl Into<String>) -> &mut Finding {
        self.found.push(Finding { id: id.into(), severity, area, message: message.into(), fix: Some(fix.into()).filter(|own: &String| !own.is_empty()), tools: &[] });
        let last = self.found.len() - 1;
        &mut self.found[last]
    }

    fn stat(&self, name: &str) -> f64 {
        self.panel.value(false, name)
    }

    fn number(&self, name: &str) -> f64 {
        self.sum.json[name].as_f64().unwrap_or(0.0)
    }

    /// The item in a slot, also one that the build cannot use.
    fn item(&self, slot: &str) -> Option<&'a Item> {
        self.read.item_in(slot)
    }

    fn enemy(&mut self, enemy: &Value) -> bool {
        let campaign = &enemy["campaign"];
        let has_monster = !enemy["monster"].is_null();
        let boss = enemy["boss"].as_str().unwrap_or_default();
        if !campaign.is_null() && !has_monster && matches!(boss, "Pinnacle" | "Uber") {
            let act = &campaign["act"];
            let (level, against) = (self.level, enemy["level"].as_f64().unwrap_or(0.0));
            self.add(
                "enemy.campaign",
                Low,
                "enemy",
                format!("damage is measured against a level {against:.0} pinnacle boss, but a level {level} character is likely in Act {act}"),
                format!("PoB's default enemy is an endgame boss with high resistances, armour and evasion, so campaign DPS looks far below the in-game skill panel. Open the enemy picker under the main skill in the sidebar and choose Use Act {act} settings, or set \"Is the enemy a Boss?\" on the Config tab."),
            );
        }
        let is_early = if self.poe2 { !campaign.is_null() } else { self.level < 40 };
        !has_monster && is_early && enemy["penalty"].as_f64() == Some(-60.0)
    }

    fn resistances(&mut self, enemy: &Value, is_early: bool) {
        let keys = self.keys;
        let (mut below, mut only_dot) = (Vec::new(), Vec::new());
        let (mut worst, mut least_kept, mut has_lower_cap) = (0.0f64, 100.0f64, false);
        for (element, own) in ELEMENTS.iter().zip(&keys.resists).take(CHAOS).filter(|(_, own)| !own.skip) {
            let (element, value) = (element.to_lowercase(), own.value);
            if own.dot_only {
                if value < 0.0 {
                    only_dot.push(format!("{element} {value:.0}% ({:.0}% of DoT)", own.dot_keep));
                }
            } else if value < own.target {
                let is_lower = own.target < 75.0;
                has_lower_cap |= is_lower;
                below.push(if is_lower { format!("{element} {value:.0}% (cap {:.0}%)", own.target) } else { format!("{element} {value:.0}%") });
                worst = worst.max(own.target - value);
                least_kept = least_kept.min(own.hit_keep);
            }
        }
        if !below.is_empty() {
            let severity = match () {
                () if is_early => if worst > 55.0 { Medium } else { Low },
                () if worst > 25.0 && least_kept > 30.0 => High,
                () => Medium,
            };
            let mut fix = if self.poe2 {
                "Characters start at -50%. Quest rewards first, then suffixes on belt, boots, rings and body armour. An elemental rune in an armour piece is +14%.".to_string()
            } else if keys.fire_res_to_cold_lightning {
                "Your fire resistance also raises cold and lightning resistance. Stack fire resistance on gear or a Ruby Flask to cap all three.".into()
            } else {
                "The campaign leaves -60% after Act 10. Resistance suffixes on rings, amulet, belt, boots, gloves and helmet close it; a Purity aura or a resistance flask covers a gap.".into()
            };
            let campaign = &enemy["campaign"];
            if is_early && self.poe2 && !campaign.is_null() {
                fix += &format!(
                    " Note: PoB defaults to the endgame -60% penalty. At level {} the character is likely in Act {} ({}%); set it with the enemy picker in the sidebar or on the Config tab.",
                    self.level, campaign["act"], campaign["penalty"]
                );
            } else if is_early {
                fix += " Note: PoB defaults to the Act 10 -60% penalty; lower it on the Config tab if still in the campaign.";
            }
            let cap = if has_lower_cap { "cap" } else { "the 75% cap" };
            self.add("res.elemental", severity, "resistances", format!("below {cap}: {}", below.join(", ")), fix);
        }
        if !only_dot.is_empty() {
            self.add(
                "res.dot",
                Low,
                "resistances",
                format!("hits converted, but negative resistance still applies to damage over time: {}", only_dot.join(", ")),
                "Hit damage is fully shifted away from these elements, so only matching ground effects or DoTs still use this resistance.",
            );
        }
        let chaos = &keys.resists[CHAOS];
        let value = chaos.value;
        if keys.chaos_immune || chaos.skip {
        } else if keys.ele_to_chaos >= 25.0 {
            if value < chaos.target {
                self.add(
                    "res.chaos-taken",
                    if value < 50.0 { High } else { Medium },
                    "resistances",
                    format!("chaos resistance is {value:.0}% ({:.0}% of elemental damage is taken as chaos)", keys.ele_to_chaos),
                    "Elemental damage shifted to chaos uses chaos resistance instead of elemental resistance. Cap chaos resistance first.",
                );
            }
        } else if chaos.dot_only && value < 0.0 {
            self.add(
                "res.chaos-dot",
                Low,
                "resistances",
                format!("chaos hits are converted, but chaos resistance is {value:.0}% against chaos DoT ({:.0}%)", chaos.dot_keep),
                "Chaos hits are fully shifted away, so only chaos damage over time still uses chaos resistance.",
            );
        } else if value < 0.0 {
            let fix = match () {
                () if self.poe2 => "Chaos damage removes twice as much energy shield, and poison bypasses it entirely.",
                () if keys.chaos_not_bypass_es => "Chaos damage is blocked by energy shield on this build, but negative chaos resistance still multiplies hits against your pool.",
                () => "Chaos damage bypasses energy shield and hits life directly.",
            };
            self.add("res.chaos", Low, "resistances", format!("chaos resistance is {value:.0}%"), fix);
        }
    }

    fn points(&mut self) {
        let level = self.level;
        let (spent, least, most) = (self.number("passivePointsSpent"), self.number("pointsAvailableMin"), self.number("pointsAvailableMax"));
        if spent > most + 1.0 {
            self.add(
                "points.over",
                High,
                "passive points",
                format!("{spent:.0} passive points spent but at level {level} the maximum is {most:.0}"),
                "Check the character level on the Tree tab. If it is right, refund the extra points.",
            )
            .tools = &["set_level"];
        } else if spent < least {
            self.add("points.unspent", Low, "passive points", format!("{spent:.0} of {least:.0} available passive points spent"), "Spend the rest on the Tree tab.");
        }
        let ascendancy = self.sum.json["ascendancyName"].as_str().unwrap_or("chosen").to_string();
        let has_ascended = ascendancy != "None";
        let used = self.number("ascendancyPointsUsed");
        let expected = f64::from(expected_ascendancy(self.poe2, level));
        if expected == 0.0 {
            if has_ascended || used > 0.0 {
                let fix = joins(
                    "The first Trial of the Sekhemas unlocks in Act 2 around level 22. Clear the ascendancy or raise the character level.",
                    "The Normal Labyrinth unlocks in Act 3 around level 33. Clear the ascendancy or raise the character level.",
                    self.poe2,
                );
                self.add("asc.early", High, "ascendancy", format!("ascendancy ({ascendancy}, {used:.0} point(s)) is not obtainable at level {level}"), fix);
            }
        } else if !has_ascended {
            self.add("asc.none", Medium, "ascendancy", "no ascendancy chosen", "Ascendancies carry 8 points of build-defining bonuses and are usually the reason to pick a class.");
        } else if used > expected {
            self.add(
                "asc.over",
                High,
                "ascendancy",
                format!("{used:.0} ascendancy points allocated, but level {level} expects at most {expected:.0}"),
                "Lower ascendancy points to match the trials/labyrinths available at this level, or raise character level.",
            );
        } else if used < expected {
            self.add("asc.under", Medium, "ascendancy", format!("{used:.0} of {expected:.0} expected ascendancy points allocated (level {level})"), "");
        }
    }

    fn supports_of(&self, group: usize, skill: usize, at_least: usize) -> usize {
        let Some(shown) = self.groups.list.get(group) else { return at_least };
        let of_gems = shown.skills.get(skill).map_or(0, |own| own.supports.iter().collect::<BTreeSet<_>>().len());
        let of_item = shown.group.slot.as_deref().and_then(|slot| self.item(slot)).map_or(0, acts_as_supports);
        at_least.max(of_gems + of_item)
    }

    /// Another skill than the main one has this many supports, so that one may be what the build plays.
    fn has_other_with(&self, target: usize) -> bool {
        let effects = &self.read.engine.skills().effects;
        let others = self.groups.list.iter().filter(|own| own.index != self.groups.main && own.group.enabled && self.read.is_slot_active(self.build, own.group));
        others.flat_map(|own| own.skills.iter().enumerate().map(move |(place, skill)| (own.index, place, skill))).any(|(group, place, skill)| {
            let is_kind = |kind: &str| {
                let added = skill.supports.iter().filter_map(|id| effects.get(id)).any(|own| own.add_skill_types.iter().any(|own| own == kind));
                added || effects.get(&skill.effect).is_some_and(|own| own.has_skill_type(kind))
            };
            !["Aura", "Curse", "Guard", "Travel"].into_iter().any(is_kind) && self.supports_of(group, place, 0) >= target
        })
    }

    fn most_links(&self) -> usize {
        let has_no_sockets = |item: &Item| item.explicits.iter().any(|line| line.text.to_ascii_lowercase().contains("has no sockets"));
        let body = !redux_calc::disabled_slots(self.build).iter().any(|slot| slot == "Body Armour") && !self.item("Body Armour").is_some_and(has_no_sockets);
        let bases = self.read.engine.bases();
        let weapon = self.item("Weapon 1").and_then(|item| bases.for_item(item)).is_some_and(|base| SIX_SOCKETS.contains(&base.item_class.as_str()));
        if body || weapon { 6 } else { 4 }
    }

    fn supports(&mut self) {
        let (level, sum) = (self.level, self.sum);
        let main_group = self.groups.main;
        let chosen = self.groups.list.get(main_group).map_or(1, |own| own.group.main_active_skill.max(1)) as usize - 1;
        let count = self.supports_of(main_group, chosen, sum.main_supports);
        let deals_damage = ["CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage"].iter().any(|name| self.stat(name) > 0.0)
            || self.panel.has_minion() && ["CombinedDPS", "TotalDPS"].iter().any(|name| self.panel.value(true, name) > 0.0);
        if let Some(main) = sum.main.as_deref().filter(|_| deals_damage) {
            let in_main: Vec<_> = sum.skills.iter().filter(|own| own.group == main_group + 1).collect();
            let minion_dps = sum.json["minionDPS"].as_f64().unwrap_or(0.0);
            let serves_others = sum.json["ascendancyName"] == "Luminary" || self.number("manaReservedPercent") >= 85.0 && self.number("totalDPS") < 50_000.0 && minion_dps < 50_000.0;
            let is_travel = TELEPORTS.contains(&main) || ATTACKING_TRAVEL.contains(&main);
            if self.poe2 {
                let target = match level {
                    65.. => 4,
                    45.. => 3,
                    25.. => 2,
                    _ => 0,
                };
                if count < target && !self.has_other_with(target) {
                    self.add(
                        "supports.main",
                        if target >= 4 && count <= 2 { High } else { Medium },
                        "supports",
                        format!("main skill {main} has {count} support(s) (expected {target}+ at level {level})"),
                        "Most published builds add supports with Jeweller's Orbs through the campaign and use 4 or 5 in the endgame. The Skills tab lists the supports that fit.",
                    )
                    .tools = &["list_valid_supports"];
                }
            } else if in_main.len() == 1 && !in_main[0].is_granted && level >= 68 && !(serves_others && is_travel) {
                let target = if level >= 85 { 5 } else { 4 }.min(self.most_links() - 1);
                if count < target && !self.has_other_with(target) {
                    self.add(
                        "supports.main",
                        if count < 3 { High } else { Medium },
                        "supports",
                        format!("main skill {main} has {count} effective support(s)"),
                        "246 of the 324 ladder characters we checked have 5 supports on their largest link. The Skills tab lists the supports that fit.",
                    )
                    .tools = &["list_valid_supports"];
                }
            }
        }
        for own in &sum.dead {
            let severity = if own.group == main_group + 1 { High } else { Medium };
            self.add(
                format!("supports.dead:{}:{}", own.gem, own.group),
                severity,
                "supports",
                format!("{} in group {} does nothing: {}", own.gem, own.group, own.reason),
                "Swap it for a support that works with this skill. The Skills tab lists the ones that fit.",
            )
            .tools = &["list_valid_supports"];
        }
        if self.poe2 && level < 25 {
            let sockets = sum.json["limits"]["baseSupportSockets"].as_u64().unwrap_or(2) as usize;
            for own in sum.skills.iter().filter(|own| own.is_on && !own.is_granted && own.supports > sockets) {
                self.add(
                    format!("supports.early:{}", own.name),
                    Medium,
                    "supports",
                    format!("{} has {} supports at level {level} (base sockets: {sockets}; Lesser Jeweller's Orbs drop around Act 3 / level 25+)", own.name, own.supports),
                    "Trim to 2 supports per skill for Act 1–2, or note that extra sockets require traded Jeweller's Orbs.",
                );
            }
        }
    }

    fn warnings(&mut self) -> Result<()> {
        let short = [("mana", "Mana", "ManaCostWarning"), ("life", "Life", "LifeCostWarning")].into_iter().find(|(_, _, name)| self.panel.has(false, name));
        if let Some((pool, _, _)) = short {
            self.add(
                "cost.main",
                High,
                "reservation",
                format!("the main skill costs more {pool} than is left unreserved"),
                "PoB counts the skill as unusable. Drop or swap a reservation, move a reservation to another pool, add reservation efficiency, or enable any reduced-cost flask or Inspiration charges on Config.",
            );
        }
        let says_the_same = |line: &str| {
            short.is_some() && line.starts_with("You do not have enough ") && !line.contains(',') && self.sum.main.as_deref().is_some_and(|main| line.contains(main))
        };
        let mut lines = Vec::new();
        for line in super::sidebar::warnings(self.read, self.build, self.panel, self.groups)? {
            let line = super::sidebar::without_colours(&line);
            if says_the_same(&line) {
                continue;
            }
            lines.push(line);
        }
        for line in lines {
            if !line.contains("passive points allocated") && !line.to_ascii_lowercase().contains("requirement") {
                let severity = if line.contains("available") { Low } else { High };
                self.add(format!("pob:{}", without_numbers(&line)), severity, "pob warning", line, "Path of Building shows this warning in its sidebar. Fix it before judging the numbers.");
            }
        }
        let active = self.sum.active;
        if active > if self.poe2 { 6 } else { 10 } {
            let fix = joins(
                "Most builds settle at 4-5. Extra power is usually better spent on a persistent buff, trigger or meta gem.",
                "Nine in ten PoE1 builds we checked use 10 skills or fewer. An aura, a trigger setup or a guard skill usually adds more.",
                self.poe2,
            );
            self.add("buttons", Low, "buttons", format!("{active} skills need a keypress"), fix);
        }
        Ok(())
    }

    fn flasks(&mut self) {
        if self.level >= 10 && !self.keys.empty_flask_charges {
            let disabled = redux_calc::disabled_slots(self.build);
            let slots: Vec<String> = (1..=5).map(|place| format!("Flask {place}")).filter(|slot| !disabled.contains(slot)).collect();
            let empty = slots.iter().filter(|slot| self.item(slot).is_none()).count();
            if empty > 0 {
                let has_no_use = self.keys.chaos_immune || self.keys.no_life_recovery_outside_leech;
                let fix = if has_no_use {
                    "Utility flasks (resistance, armour, evasion or quicksilver) cover most gaps. Flasks with 'used when' enchants need no keypress."
                } else {
                    "A life flask, a resistance or armour utility flask and a quicksilver flask cover most gaps. Flasks with 'used when' enchants need no keypress."
                };
                self.add("flasks.empty", if empty >= 3 { Medium } else { Low }, "flasks", format!("{empty} of {} flask slots empty", slots.len()), fix);
            }
        }
        let has_god = ["pantheonMajorGod", "pantheonMinorGod"].iter().any(|name| self.sum.json[name] != "None");
        if self.level >= 60 && !has_god {
            self.add(
                "pantheon",
                Low,
                "pantheon",
                "no pantheon gods chosen",
                "Pantheon powers are free defences unlocked in the campaign; set them on the Config tab so the calculation includes them.",
            );
        }
    }

    fn spirit_and_charms(&mut self) {
        let (keys, level) = (self.keys, self.level);
        let (most, reserved, left) = (self.number("spirit"), self.number("spiritReserved"), self.number("spiritUnreserved"));
        if left < 0.0 && !keys.no_spirit {
            let fix = if level >= 35 && most < 30.0 && !keys.cannot_gain_spirit_from_equipment {
                "Imported builds sometimes omit campaign quest Spirit (30 after Act 1, 60 after Act 3, 100 after Act 5). On a 1.0 tree, take the campaign rewards around the class start, or trim reservations / add Spirit on sceptre, amulet or body armour."
            } else {
                "Disable or trim a persistent buff, minion or meta gem, or add spirit on sceptre, amulet or body armour."
            };
            self.add("spirit.over", High, "spirit", format!("spirit is over-reserved by {:.0} ({reserved:.0} reserved of {most:.0})", -left), fix);
        } else if level >= 15 && left >= 30.0 && !keys.ancestral_bond && !keys.no_spirit {
            self.add(
                "spirit.unused",
                if reserved == 0.0 { Medium } else { Low },
                "spirit",
                format!("{left:.0} of {most:.0} spirit unreserved"),
                "Spirit is only useful when spent. A herald reserves 30; meta gems reserve more.",
            );
        }
        let (limit, empty, equipped) = (self.number("charmLimit"), self.number("emptyCharms"), self.number("charmsEquipped"));
        if level >= 15 && limit > 0.0 && empty > 0.0 && !keys.empty_charm_scaling && !keys.charm_limit_override_zero {
            self.add(
                "charms.empty",
                Medium,
                "charms",
                format!("{empty:.0} of {limit:.0} charm slots empty"),
                "Charms trigger automatically and are the cheapest answer to a specific ailment. Unique charms add a large rider on top.",
            );
        }
        if equipped > limit {
            let fix = if keys.charm_limit_override_zero {
                "Oasis sets your charm limit to 0, so equipped charms do nothing."
            } else {
                "The extra charms do nothing. Charm slots are a belt property; a Heavy Belt base can carry up to 3."
            };
            self.add("charms.over", Low, "charms", format!("{equipped:.0} charms equipped but the character allows {limit:.0} charm slot(s)"), fix);
        }
    }

    fn conflicts(&mut self) {
        const AREA: &str = "interactions";
        let keys = self.keys;
        let [life, shield, armour, evasion, accuracy] = ["Life", "EnergyShield", "Armour", "Evasion", "Accuracy"].map(|name| self.stat(name));
        if keys.chaos_immune && keys.es_bypass > 0.0 && keys.mana_first == 0.0 && !keys.eternal_life {
            self.add(
                "anti.ci-bypass",
                High,
                AREA,
                format!("{:.0}% of hit damage bypasses Energy Shield with Chaos Inoculation (1 Life)", keys.es_bypass),
                "Any hit that bypasses energy shield kills a 1-life character unless Mind Over Matter or Eternal Life catches it. Remove the ES-bypass item (such as Atziri's Disdain) or drop Chaos Inoculation.",
            );
        }
        if keys.holds("Precise Technique") && !keys.chaos_immune && life > 0.0 && accuracy <= life {
            self.add(
                "anti.precise-technique",
                High,
                AREA,
                format!("Precise Technique is inactive: Accuracy ({accuracy:.0}) is not higher than maximum Life ({life:.0})"),
                "Raise Accuracy above maximum Life (Precision, accuracy on gear or tree) to re-enable the 40% more attack damage multiplier.",
            );
        }
        if keys.holds("Ghost Dance") && shield > evasion && shield > 100.0 {
            self.add(
                "anti.ghost-dance",
                Medium,
                AREA,
                format!("Energy Shield ({shield:.0}) exceeds Evasion ({evasion:.0}) with Ghost Dance"),
                "Ghost Dance prevents recovering Energy Shield above your Evasion Rating. Raise Evasion or trim excess Energy Shield.",
            );
        }
        let capped = ["Scarred Faith", "Divine Shield"].into_iter().find(|name| keys.holds(name));
        if let Some(name) = capped.filter(|_| shield > armour && shield > 100.0) {
            self.add(
                "anti.es-above-armour",
                Medium,
                AREA,
                format!("Energy Shield ({shield:.0}) exceeds Armour ({armour:.0}) with {name}"),
                format!("{name} prevents recovering Energy Shield above your Armour. Raise Armour or trim excess Energy Shield."),
            );
        }
        let in_use = |slot: &str| self.item(slot).filter(|_| self.poe2 || self.build.active_item_set_ref().is_none_or(|set| set.weapon_set < 2));
        if keys.hollow_palm && (in_use("Weapon 1").is_some() || in_use("Weapon 2").is_some()) {
            self.add(
                "anti.hollow-palm",
                High,
                AREA,
                "Hollow Palm Technique is allocated while a weapon or off-hand item is equipped",
                "Hollow Palm only works while both hand slots are empty. Unequip Weapon 1 and Weapon 2, or refund Hollow Palm Technique.",
            );
        }
        if let Some(body) = self.item("Body Armour").filter(|body| keys.smith_masterwork && body.rarity != ItemRarity::Normal) {
            self.add(
                "anti.smith-masterwork",
                High,
                AREA,
                format!("Smith's Masterwork requires a Normal Body Armour, but {} is {}", names_of(body).0, rarity_of(body)),
                "Equip a Normal (white) Body Armour so Smith's Masterwork forged bonuses apply.",
            );
        }
        let reserved = self.stat("SpiritReserved");
        if keys.no_spirit && reserved > 0.0 {
            self.add(
                "anti.embrace-night",
                High,
                AREA,
                format!("Embrace the Night sets Spirit to 0, but {reserved:.0} Spirit is reserved"),
                "Disable spirit-reserving persistent buffs, minions or meta gems, or drop Embrace the Night.",
            );
        }
        let lightning = self.stat("LightningResist");
        if keys.doryani_prototype && lightning > 0.0 {
            self.add(
                "anti.doryani-res",
                Medium,
                AREA,
                format!("Lightning Resistance is +{lightning:.0}% with Doryani's Prototype"),
                "Doryani's Prototype sets nearby enemies' Lightning Resistance equal to yours. Lower your Lightning Resistance (ideally deep negative) to multiply damage.",
            );
        }
        if keys.delirious_no_normal_jewels {
            let tree = &self.groups.on;
            let is_cluster_socket = |id: &u32| tree.words.nodes.get(id).is_some_and(|own| own.expansion_jewel.is_some());
            let still_works = |item: &Item| ["Cluster", "Passage", "Mycelium"].iter().any(|word| item.base_name.contains(word));
            let dead = self.build.socketed_jewels().into_iter().filter(|(id, item)| !is_cluster_socket(id) && !still_works(item)).count();
            if dead > 0 {
                self.add(
                    "anti.delirious-jewels",
                    Medium,
                    AREA,
                    format!("{dead} regular jewel(s) socketed in the tree do nothing under 'That didn't happen!'"),
                    "Refund those jewel sockets or replace them with cluster jewels.",
                );
            }
        }
    }

    fn pools(&mut self) {
        const AREA: &str = "survivability";
        let (keys, level) = (self.keys, self.level);
        let (life, shield) = (self.stat("Life"), self.stat("EnergyShield"));
        let shields_mana = !self.poe2 && keys.es_protects_mana;
        let ward = self.stat(if self.poe2 { "RunicWard" } else { "Ward" });
        let pools = [
            if keys.chaos_immune { 0.0 } else { life },
            if shields_mana && keys.mana_first == 0.0 { 0.0 } else { shield },
            if keys.mana_first > 0.0 { self.stat("ManaUnreserved") + if shields_mana { shield } else { 0.0 } } else { 0.0 },
            ward,
        ];
        if level >= 30 && pools.iter().all(|own| *own < LOW_POOL) {
            let (message, fix) = if keys.chaos_immune {
                (format!("energy shield {shield:.0} at level {level} (Chaos Inoculation)"), "Chaos Inoculation sets maximum life to 1, so energy shield is your entire hit pool.")
            } else if shields_mana && keys.mana_first == 0.0 && shield >= LOW_POOL {
                (
                    format!("life {life:.0} at level {level} (Eldritch Battery moves energy shield to mana)"),
                    "Without Mind Over Matter, energy shield under Eldritch Battery does not protect life against hits.",
                )
            } else {
                (format!("life {life:.0} and energy shield {shield:.0} at level {level}"), "Defensive pools are very low for this level.")
            };
            self.add("pool.low", High, AREA, message, fix);
        }
        if self.poe2 {
            return;
        }
        let effects = &self.read.engine.skills().effects;
        let mut played = self.groups.list.iter().flat_map(|own| &own.skills).filter_map(|own| effects.get(&own.effect));
        if !played.any(|own| matches!(own.name.as_str(), "Righteous Fire" | "Righteous Fire of Arcane Devotion")) {
            return;
        }
        if keys.chaos_immune {
            self.add("rf.ci", High, AREA, "Righteous Fire cannot run with Chaos Inoculation", "Righteous Fire shuts off at 1 life. Drop Chaos Inoculation or swap Righteous Fire.");
        } else if self.stat("FireBuildDegen") > 0.0 && !keys.no_life_recovery_outside_leech && !keys.dissolution && !keys.agnostic {
            let mut net = self.stat("NetLifeRegen");
            if keys.mana_first > 0.0 {
                net += self.stat("NetEnergyShieldRegen") + self.stat("NetManaRegen");
            } else if self.stat("EnergyShieldRegenRecovery") > 0.0 && !keys.es_protects_mana {
                net += self.stat("NetEnergyShieldRegen");
            }
            if net < -1.0 {
                self.add(
                    "rf.degen",
                    if net < -100.0 { High } else { Medium },
                    AREA,
                    format!("Righteous Fire outburns recovery (net {net:.0}/s)"),
                    "Raise maximum fire resistance, add life or energy shield regeneration, or enable active recovery buffs on the Config tab.",
                );
            }
        }
    }

    fn movement(&mut self) {
        const AREA: &str = "movement";
        let speed = self.stat("MovementSpeedMod");
        if self.level < 15 || speed >= 1.15 || self.sum.main.as_deref().is_some_and(|main| TELEPORTS.contains(&main)) {
            return;
        }
        let travels = |name: &str| TELEPORTS.contains(&name) || ATTACKING_TRAVEL.contains(&name);
        let has_travel = self.sum.skills.iter().any(|own| own.is_on && travels(&own.name));
        let is_on = |slot: &str| self.build.active_item_set_ref().is_some_and(|set| set.active_slots.get(slot) == Some(&true));
        let is_quicksilver_off = |slot: String| !is_on(&slot) && self.item(&slot).is_some_and(|item| self.read.base_of(item).to_ascii_lowercase().contains("quicksilver"));
        let has_roots = !self.poe2 && self.item("Boots").is_some_and(|boots| names_of(boots).1 == Some("Kaom's Roots"));
        let message = format!("movement speed is {:+.0}%", (speed - 1.0) * 100.0);
        if !self.poe2 && (1..=5).map(|place| format!("Flask {place}")).any(is_quicksilver_off) {
            self.add(
                "movement",
                Low,
                AREA,
                message + " (Quicksilver Flask not active in PoB)",
                "Toggle your Quicksilver Flask active on the Items tab to include its movement speed, or add movement speed on boots.",
            );
        } else if has_roots {
            self.add("movement", Low, AREA, message, "Kaom's Roots carries no movement speed by design; rely on travel skills or a Quicksilver Flask.");
        } else if has_travel {
            self.add("movement", Low, AREA, message, "Your travel skill covers movement, though boots movement speed still speeds up dodging and Shield Charge.");
        } else {
            let fix = joins(
                "57 of 63 published builds have movement speed on their boots, usually 20-35%. It makes the campaign faster and helps you avoid hits.",
                "317 of the 327 ladder characters we checked have at least +15%, and 302 have at least +30%, with their flasks active. It makes the campaign faster and helps you avoid hits.",
                self.poe2,
            );
            self.add("movement", Medium, AREA, message, fix);
        }
    }

    fn requirements(&mut self) -> Result<()> {
        const AREA: &str = "requirements";
        const LEVEL_FIX: &str = "Use an item or gem you can have at this level, or lower the gem's level. If you are planning for a higher level, raise the character level on the Tree tab.";
        let needs = &self.sum.json["requirements"];
        let level = self.level;
        let number = |own: &Value| own.as_f64().unwrap_or(0.0);
        let mut binding = BTreeSet::new();
        let attributes: &[&str] = if self.keys.omni_req { &["omni", "str", "dex", "int"] } else { &["str", "dex", "int"] };
        for attribute in attributes {
            let own = &needs[attribute];
            let from = own["from"].as_str();
            binding.extend(from);
            if own["met"] == false {
                self.add(
                    format!("req.{attribute}"),
                    High,
                    AREA,
                    format!("{attribute} {:.0} needed, {:.0} available (from {})", number(&own["need"]), number(&own["have"]).trunc(), from.unwrap_or("?")),
                    "Only the highest requirement counts; they do not add up. Get more of the attribute from the tree or gear, lower the gem's level, or swap the item or gem that needs it.",
                );
            }
        }
        let over = needs["overLevel"].as_array().map_or(&[][..], Vec::as_slice);
        for own in over {
            let text = |name: &str| own[name].as_str().unwrap_or("?");
            let (kind, name, group) = (text("kind"), text("name"), number(&own["group"]));
            let what = match own["tier"].as_f64() {
                _ if kind == "item" => format!("item {name} ({})", text("slot")),
                _ if own["lineage"] == true => format!("lineage support {name} (group {group:.0})"),
                Some(tier) => format!("{kind} {name} (tier {tier:.0}, group {group:.0})"),
                None => format!("{kind} {name} {:.0} (group {group:.0})", number(&own["gemLevel"])),
            };
            self.add(
                format!("req.level:{kind}:{name}"),
                High,
                AREA,
                format!("character level {:.0} needed, the build is level {level} (from {what})", number(&own["need"])),
                LEVEL_FIX,
            )
            .tools = &["list_gems", "list_valid_supports", "list_bases", "set_gem_levels", "set_level"];
        }
        let own = &needs["level"];
        if over.is_empty() && own["met"] == false {
            let from = own["from"].as_str().unwrap_or("?");
            self.add("req.level", High, AREA, format!("character level {:.0} needed, the build is level {level} (from {from})", number(&own["need"])), LEVEL_FIX).tools =
                &["set_gem_levels", "set_level"];
        }
        let mut wasted = Vec::new();
        let disabled = redux_calc::disabled_slots(self.build);
        let slots = self.build.active_item_set_ref().into_iter().flat_map(|set| &set.slots).filter(|(slot, _)| !disabled.contains(slot));
        for (slot, item) in slots.filter_map(|(slot, id)| Some((slot.as_str(), self.build.items.get(id)?))) {
            if matches!(item.rarity, ItemRarity::Unique | ItemRarity::Relic) || self.keys.giants_blood && matches!(slot, "Weapon 1" | "Weapon 2") {
                continue;
            }
            let Some(item) = self.read.read_item(item)? else { continue };
            if binding.contains(format!("item {} ({slot})", item.name).as_str()) {
                continue;
            }
            let lines = item.explicit_lines.iter().filter(|line| line.line.to_ascii_lowercase().contains("reduced attribute requirements"));
            wasted.extend(lines.map(|line| format!("{} ({slot}): {}", item.name, line.line)));
        }
        if !wasted.is_empty() {
            wasted.sort();
            self.add(
                "gear.reduced-req",
                Low,
                "gear",
                format!("{} affix(es) spent on reduced attribute requirements: {}", wasted.len(), wasted.join("; ")),
                "This affix is usually wasted. Resistance, life or the attribute itself would help more in the same place. Keep it only if the item is the best you can get and nothing else meets the requirement.",
            );
        }
        Ok(())
    }

    fn gem_errors(&mut self) {
        let used = self.groups.list.iter().filter(|own| own.group.enabled && self.read.is_slot_active(self.build, own.group));
        let gems = used.flat_map(|own| &own.gems).filter(|(_, gem, _)| gem.enabled);
        let errors: Vec<String> = gems.filter_map(|(_, _, own)| Some(format!("{}: {}", own.name, own.error.as_ref()?))).collect();
        if !errors.is_empty() {
            self.add(
                "gems.errors",
                High,
                "gems",
                format!("{} gem problem(s): {}", errors.len(), errors.join("; ")),
                "PoB does not recognise the gem's name, or a support sits where an active skill is needed. Fix the name or replace the gem.",
            );
        }
    }
}

impl Read<'_> {
    /// The findings that the player chose not to see, and up to which severity.
    fn ignored_findings(&self) -> Vec<(String, Severity)> {
        let Some(own) = self.build.unread.get("IgnoredFindings") else { return Vec::new() };
        let part = |xml: &str, name: &str| {
            let start = xml.find(&format!(" {name}=\""))? + name.len() + 3;
            let text = &xml[start..start + xml[start..].find('"')?];
            Some(text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
        };
        own.xml.iter().flat_map(|xml| xml.split("<Finding").skip(1)).filter_map(|xml| Some((part(xml, "id")?, Severity::by_name(&part(xml, "severity")?)?))).collect()
    }
}

fn sanity_check(read: &Read) -> Result<Value> {
    let build = read.settled();
    let panel = Panel::new(read, &build)?;
    let groups = read.groups(&build)?;
    let keys = Profile::of(read, &build, &panel, &groups)?;
    let sum = read.summary(&build, &panel, &groups, &keys)?;
    let enemy = super::sidebar::enemy(read)?;
    let mut check = Check { read, build: &build, panel: &panel, groups: &groups, keys: &keys, sum: &sum, poe2: read.is_poe2(), level: i64::from(build.level), found: Vec::new() };
    let is_early = check.enemy(&enemy);
    check.resistances(&enemy, is_early);
    check.points();
    check.supports();
    check.warnings()?;
    if check.poe2 { check.spirit_and_charms() } else { check.flasks() }
    check.conflicts();
    check.pools();
    check.movement();
    check.requirements()?;
    check.gem_errors();
    let mut found = check.found;
    found.sort_by(|a, b| (a.severity, a.area).cmp(&(b.severity, b.area)));
    let hidden = read.ignored_findings();
    let mut counts = [0; 3];
    let mut ignored = 0;
    let mut rows = Vec::new();
    for own in found {
        let is_hidden = hidden.iter().any(|(id, up_to)| *id == own.id && *up_to <= own.severity);
        if is_hidden { ignored += 1 } else { counts[own.severity as usize] += 1 }
        let mut row = json!({ "id": own.id, "severity": own.severity.name(), "area": own.area, "message": own.message, "fix": own.fix, "ignored": is_hidden });
        if !own.tools.is_empty() {
            row["tools"] = json!(own.tools);
        }
        rows.push(row);
    }
    Ok(json!({ "findings": rows, "high": counts[0], "medium": counts[1], "low": counts[2], "ignored": ignored }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_keeps_its_name_when_its_numbers_change() {
        assert_eq!(without_numbers("You have 12 of 3.5 left"), "You have # of #.# left");
    }
}
