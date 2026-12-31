use redux_core::Game;
use redux_mods::{AilmentSteps, DamagingAilment, ModFlags};

use super::breakdown::Lists;
use super::defence_steps::{whole, DAMAGE_TYPES};
use super::steps::{ends_at, general, times};

const NAMES: [(&str, DamagingAilment); 3] =
    [("Bleed", DamagingAilment::Bleed), ("Ignite", DamagingAilment::Ignite), ("Poison", DamagingAilment::Poison)];
const DPS_CAP: f64 = 35_791_394.0;

/// The number a line starts from, and how often a critical hit left the ailment that counts.
struct Strongest {
    averages: [f64; 2],
    portions: [f64; 2],
}

/// One damaging ailment with the numbers that follow from its parts.
pub(crate) struct Ailment<'a> {
    game: Game,
    ailment: DamagingAilment,
    parts: &'a AilmentSteps,
}

pub(super) fn ailment_steps(lists: &Lists, hand: Option<&str>, key: &str) -> Option<Vec<String>> {
    let (name, ailment) = NAMES.into_iter().find(|(name, _)| key.starts_with(name))?;
    let part = &key[name.len()..];
    let actor = lists.actor;
    let hands = [Some("MainHand"), Some("OffHand"), None].map(|hand| actor.ailment_steps(hand, ailment));
    // Each hand writes over what the hand before it left for the character.
    let parts = match hand {
        Some("MainHand") => hands[0],
        Some(_) => hands[1],
        None => hands[2].or(hands[1]).or(hands[0]),
    }?;
    let of_character = hand.is_none();
    let label = match hand {
        Some("MainHand") => Some("Main Hand"),
        Some(_) => Some("Off Hand"),
        None => None,
    };
    if of_character && label.is_none() && hands[2].is_none() && matches!(part, "Chance" | "DotMulti" | "Damage") {
        return None;
    }
    let shown = Ailment::new(lists.base.game, ailment, parts)?;
    match part {
        "StackPotential" if of_character => shown.stack_potential(lists, name),
        "RollAverage" if of_character => shown.roll_average(name),
        "EffMult" if of_character => shown.enemy_effect(lists),
        "Duration" if of_character => Some(shown.duration_lines()),
        "Chance" => shown.chance_lines(label),
        "DotMulti" => shown.dot_multi_lines(),
        "Damage" => shown.damage_lines(name, label),
        "DPS" if !of_character => {
            let mut lines = Vec::new();
            if shown.is_poe1_bleed() {
                lines.extend(["^x5CF0BBNOTE: Calculation uses new Weighted Avg formula for critical hits".to_string(), String::new()]);
            }
            lines.extend(label.map(|label| format!("{label}:")));
            lines.extend(shown.dps_lines(name)?);
            Some(lines)
        }
        "DPS" => {
            let mut lines = shown.derivation(name);
            if hands[2].is_some() {
                lines.push(String::new());
                lines.extend(shown.dps_lines(name)?);
            } else if shown.is_poe1_poison() {
                if hands[0].is_some() && hands[1].is_some() {
                    return None;
                }
            } else if lists.base.skill.flags.contains(ModFlags::UNARMED) && hands[1].is_none() {
                return None;
            } else if lists.base.skill.off_hand.is_some() {
                lines.extend(shown.of_both_hands([hands[0], hands[1]].map(|hand| hand.filter(|steps| steps.dps > 0.0)))?);
            }
            Some(lines)
        }
        _ => None,
    }
}

impl<'a> Ailment<'a> {
    pub(crate) fn new(game: Game, ailment: DamagingAilment, parts: &'a AilmentSteps) -> Option<Self> {
        let ailment = Self { game, ailment, parts };
        ailment.is_whole().map(|()| ailment)
    }

    /// What PoB writes down for the character, whichever hand it came from.
    pub(crate) fn numbers(&self) -> Vec<(&'static str, f64)> {
        let potential = self.potential();
        let [duration, effect, roll] = [self.duration(), self.effect(), self.roll() * 100.0];
        let (chance, magnitude) = ((self.chance_per_hit() * 1e11).round() / 1e9, self.parts.magnitude);
        match (self.ailment, self.is_poe1()) {
            (DamagingAilment::Bleed, true) => {
                vec![("BleedStackPotential", potential), ("BleedRollAverage", roll), ("BleedEffMult", effect), ("BleedDuration", duration)]
            }
            (DamagingAilment::Ignite, true) => vec![
                ("IgniteStackPotential", potential),
                ("IgniteRollAverage", roll),
                ("IgniteEffMult", effect),
                ("IgniteDuration", duration),
                ("IgniteChancePerHit", chance),
            ],
            (DamagingAilment::Poison, true) => vec![("PoisonEffMult", effect), ("PoisonDuration", duration)],
            (DamagingAilment::Bleed, false) => vec![
                ("BleedStackPotentialPercent", potential * 100.0),
                ("BleedRollAverage", roll),
                ("BleedEffMult", effect),
                ("BleedDuration", duration),
                ("BleedChancePerHit", chance),
                ("BleedMagnitudeEffect", magnitude),
            ],
            (DamagingAilment::Ignite, false) => vec![
                ("IgniteStackPotentialPercent", potential * 100.0),
                ("IgniteRollAverage", roll),
                ("IgniteEffMult", effect),
                ("IgniteDuration", duration),
                ("IgniteChancePerHit", chance),
                ("IgniteMagnitudeEffect", magnitude),
            ],
            (DamagingAilment::Poison, false) => vec![
                ("PoisonStackPotentialPercent", potential * 100.0),
                ("PoisonRollAverage", roll),
                ("PoisonEffMult", effect),
                ("PoisonDuration", duration),
                ("PoisonChancePerHit", chance),
                ("PoisonMagnitudeEffect", magnitude),
            ],
        }
    }

    fn is_poe1(&self) -> bool {
        self.game == Game::Poe1
    }

    fn is_poe1_bleed(&self) -> bool {
        self.is_poe1() && self.ailment == DamagingAilment::Bleed
    }

    fn is_poe1_poison(&self) -> bool {
        self.is_poe1() && self.ailment == DamagingAilment::Poison
    }

    fn potential(&self) -> f64 {
        self.parts.stacks / self.parts.max_stacks
    }

    /// Where between its lowest and highest roll the ailment that counts lands.
    fn roll(&self) -> f64 {
        let AilmentSteps { stacks, max_stacks, .. } = *self.parts;
        if self.potential() > 1.0 { (stacks - (max_stacks - 1.0) / 2.0) / (stacks + 1.0) } else { 0.5 }
    }

    fn duration(&self) -> f64 {
        self.parts.base_duration * self.parts.duration_multiplier / self.parts.rate / self.parts.expiry
    }

    fn chance_per_hit(&self) -> f64 {
        let AilmentSteps { chance, crit_chance, .. } = *self.parts;
        chance[0] * (1.0 - crit_chance) + chance[1] * crit_chance
    }

    fn effect(&self) -> f64 {
        let parts = self.parts;
        (1.0 - parts.resist / 100.0) * (1.0 + parts.taken_increased / 100.0) * parts.taken_more
    }

    fn crit_present(&self) -> f64 {
        let crit = self.parts.crit_chance;
        if self.is_poe1_poison() { crit } else { 1.0 - (1.0 - crit).max(0.0).powf(self.potential().max(1.0)) }
    }

    fn strongest(&self) -> Strongest {
        let (parts, roll, crit) = (self.parts, self.roll(), self.crit_present());
        let averages = [0, 1].map(|at| {
            let [low, high] = parts.ranges[at];
            (low + (high - low) * roll) * parts.dot_multi[at]
        });
        Strongest { averages, portions: self.portions(crit) }
    }

    fn portions(&self, crit: f64) -> [f64; 2] {
        let from = [self.parts.chance[0] * (1.0 - crit), self.parts.chance[1] * crit];
        from.map(|part| part / (from[0] + from[1]))
    }

    fn hit_effects(&self) -> f64 {
        self.parts.ruthless * self.parts.fist_of_war * self.parts.warcry
    }

    fn active(&self) -> f64 {
        if self.is_poe1_poison() { 1.0 } else { self.parts.stacks.min(self.parts.max_stacks) }
    }

    /// What one application deals a second before the enemy and everything that only shows in the total.
    fn base_dps(&self) -> f64 {
        let Strongest { averages, portions } = self.strongest();
        let source = averages[0] * portions[0] + averages[1] * portions[1];
        source * self.parts.percent_per_second * self.hit_effects() * if self.is_poe1() { 1.0 } else { self.parts.magnitude }
    }

    fn total_multiplier(&self) -> f64 {
        self.parts.rate * self.active() * self.effect() * if self.is_poe1() { self.parts.magnitude } else { 1.0 }
    }

    /// The parts have to lead to the engine's own number, or one of them is missing.
    fn is_whole(&self) -> Option<()> {
        ends_at(self.base_dps() * self.total_multiplier(), self.parts.dps)
    }

    fn duration_lines(&self) -> Vec<String> {
        let parts = self.parts;
        let mut lines = vec![format!("{:.2}s ^8(base duration)", parts.base_duration)];
        times(&mut lines, rounded(parts.duration_multiplier), "duration modifier");
        let rate = if self.is_poe1() && self.ailment != DamagingAilment::Ignite { "damage rate modifier" } else { "burn rate modifier" };
        for (divisor, text) in [(rounded(parts.rate), rate), (rounded(parts.expiry), "debuff expires slower/faster")] {
            if divisor != 1.0 {
                lines.push(format!("/ {divisor:.2} ^8({text})"));
            }
        }
        lines.push(format!("= {:.2}s", self.duration()));
        lines
    }

    fn chance_lines(&self, label: Option<&str>) -> Option<Vec<String>> {
        let [normal, crit] = self.parts.chance;
        if self.crit_present() == 0.0 && normal != crit {
            return None;
        }
        let mut lines: Vec<String> = label.map(|label| format!("{label}:")).into_iter().collect();
        lines.extend(chance_lines(self.parts.chance, self.crit_present()));
        Some(lines)
    }

    fn dot_multi_lines(&self) -> Option<Vec<String>> {
        let [normal, crit] = self.parts.dot_multi;
        if !self.is_poe1() || normal == crit {
            return None;
        }
        // PoB takes the chance of a normal hit before overlapping ailments count.
        let from = [self.parts.chance[0] * (1.0 - self.parts.crit_chance), self.parts.chance[1] * self.crit_present()];
        let [of_normal, of_crit] = from.map(|part| part / (from[0] + from[1]));
        let mut lines = Vec::new();
        for (portion, multiplier, title, kind) in [(of_normal, normal, "Non-crits", "non-crits"), (of_crit, crit, "Crits", "crits")] {
            if portion > 0.0 {
                lines.push(format!("Contribution from {title}:"));
                lines.push(format!("{multiplier:.2} ^8(dot multiplier for {kind})"));
                lines.push(format!("x {portion:.4} ^8(portion of instances created by {kind})"));
                lines.push(format!("= {:.2}", multiplier * portion));
            }
        }
        if of_normal > 0.0 && of_crit > 0.0 {
            lines.push("Effective DoT Multiplier:".into());
            lines.push(format!("{:.2} + {:.2}", normal * of_normal, crit * of_crit));
            lines.push(format!("= {:.2}", normal * of_normal + crit * of_crit));
        }
        Some(lines)
    }

    fn damage_lines(&self, name: &str, label: Option<&str>) -> Option<Vec<String>> {
        let dps = self.parts.dps.min(DPS_CAP);
        let mut lines: Vec<String> = label.map(|label| format!("{label}:")).into_iter().collect();
        let (shown, first, last) = match (self.is_poe1(), self.ailment) {
            (true, DamagingAilment::Poison) => (dps, "damage per second", "damage per poison stack"),
            (true, DamagingAilment::Ignite) => (dps, "damage per second", "damage per ignite stack"),
            (true, DamagingAilment::Bleed) => return None,
            (false, _) => (self.base_dps(), "DPS of all stacks", "total damage of all stacks"),
        };
        let duration = if self.is_poe1() { format!("{} duration", name.to_lowercase()) } else { "ailment duration".into() };
        lines.push(format!("{shown:.1} ^8({first})"));
        lines.push(format!("x {:.2}s ^8({duration})", self.duration()));
        lines.push(format!("= {:.1} ^8{last}", dps * self.duration()));
        Some(lines)
    }

    fn enemy_effect(&self, lists: &Lists) -> Option<Vec<String>> {
        let parts = self.parts;
        let form = if parts.resisted_as == 0 { "physical damage reduction" } else { "resistance" };
        let hit = [None, Some("OffHand"), Some("MainHand")].into_iter().find_map(|hand| lists.actor.hit_steps(hand));
        let mut lines = Vec::new();
        if parts.resisted_as != 0 && hit?.types[parts.resisted_as].enemy.equals_yours {
            lines.push(format!("Enemy {form}: {}% ^8(Your {} Resistance)", whole(parts.resist), DAMAGE_TYPES[parts.resisted_as]));
        } else if parts.resist != 0.0 {
            lines.push(format!("Enemy {form}: {}%", whole(parts.resist)));
        }
        lines.push("Effective DPS modifier:".into());
        times(&mut lines, 1.0 - parts.resist / 100.0, form);
        times(&mut lines, 1.0 + parts.taken_increased / 100.0, "increased/reduced damage taken");
        times(&mut lines, rounded(parts.taken_more), "more/less damage taken");
        lines.push(format!("= {:.3}", self.effect()));
        Some(lines)
    }

    fn stack_potential(&self, lists: &Lists, name: &str) -> Option<Vec<String>> {
        let parts = self.parts;
        if self.is_poe1_poison() || (self.is_poe1() && lists.sum(&format!("{name}StackPotentialOverride"), redux_mods::ModType::Override).unwrap_or(0.0) != 0.0) {
            return None;
        }
        let mut lines = match (self.is_poe1(), self.ailment) {
            (true, DamagingAilment::Bleed) => vec!["Ratio of bleed stacks to maximum active bleeds:".to_string()],
            (true, _) => vec!["^x5CF0BBNOTE: Calculation uses a Weighted Avg formula".into(), String::new()],
            _ => vec!["^x5CF0BBThe percentage of your max stacks that are applied on average if you are attacking constantly".into(), String::new()],
        };
        if let Some(configured) = parts.configured {
            lines.push(format!("{configured:.2} ^8(ailment stacks config override)"));
        } else {
            let (chance, duration) = (self.chance_per_hit(), self.duration());
            let paced = if parts.hit_rate > 0.0 { duration * parts.hit_rate } else { 1.0 };
            ends_at(parts.hit_chance * chance * paced * parts.dps_multiplier * parts.totems, parts.stacks)?;
            let applies = if self.is_poe1() { format!("chance to {}", name.to_lowercase()) } else { "chance to apply".into() };
            lines.push(format!("{:.2} ^8(chance to hit)", parts.hit_chance));
            lines.push(format!("* {chance:.2} ^8({applies})"));
            if parts.has_cooldown && !self.is_poe1_bleed() {
                return None;
            }
            if parts.hit_rate > 0.0 {
                let what = match (self.is_poe1(), self.ailment) {
                    (true, DamagingAilment::Bleed) => "Bleed duration",
                    (true, _) => "Ignite Duration",
                    _ => "Duration",
                };
                lines.push(format!("* ({duration:.2} / {:.2}) ^8({what} / Attack Time)", 1.0 / parts.hit_rate));
            }
            if rounded(parts.dps_multiplier) != 1.0 {
                lines.push(format!("* {} ^8(DPS multiplier for this skill)", general(parts.dps_multiplier)));
            }
            if self.is_poe1_bleed() && parts.totems != 1.0 {
                lines.push(format!("* {} ^8(active number of Totems)", whole(parts.totems)));
            }
        }
        lines.push(format!("/ {} ^8(max number of stacks)", whole(parts.max_stacks)));
        lines.push(format!("= {:.2}", self.potential()));
        Some(lines)
    }

    fn roll_average(&self, name: &str) -> Option<Vec<String>> {
        if self.is_poe1_poison() {
            return None;
        }
        let roll = self.roll() * 100.0;
        let AilmentSteps { stacks, max_stacks, .. } = *self.parts;
        let note = "^x5CF0BB";
        let mut lines = if self.is_poe1() {
            let (kind, other) = if self.ailment == DamagingAilment::Bleed { ("a Bleed", "bleed") } else { ("an ignite", "Ignite") };
            vec![
                format!("{note}This is the average roll of {kind} affecting the enemy if you are constantly attacking"),
                format!("{note}If attacking constantly, your average strongest {other} currently achieves ^7{roll:.2}%{note} of its max damage"),
                String::new(),
                format!("Average {name} Roll:"),
            ]
        } else {
            vec![
                format!("{note}This is the average roll of an ailment affecting the enemy if you are constantly attacking"),
                format!("{note}Uses a weighted average formula when stack potential is over 100%"),
                format!("{note}If hitting constantly, your average strongest ailment currently achieves ^7{roll:.2}%{note} of its max damage"),
                String::new(),
                "Average Roll:".into(),
            ]
        };
        if stacks >= max_stacks {
            lines.push(format!("{stacks:.2} - ({max_stacks:.2} - 1)/2"));
            lines.push(format!("/ ({stacks:.2} + 1)"));
            lines.push(format!("= {roll:.2}%"));
        } else {
            let what = if self.is_poe1() { format!("{}s", name.to_lowercase()) } else { "applications".into() };
            lines.push(format!("50% (averaging <= {} {what})", whole(max_stacks)));
        }
        Some(lines)
    }

    fn derivation(&self, name: &str) -> Vec<String> {
        if self.is_poe1_poison() {
            return vec!["Ailment mode: Average Damage ^8(can be changed in the Configuration tab)".into()];
        }
        let parts = self.parts;
        let (roll, Strongest { averages: [normal, crit], .. }) = (self.roll() * 100.0, self.strongest());
        let rolled = |[low, high]: [f64; 2]| format!("{low:.0} + ({high:.0} - {low:.0}) * {roll:.2}%");
        if !self.is_poe1() {
            let note = "^8min combined sources + (max combined sources - min combined sources) * average roll";
            let mut lines = vec!["Non-Crit Dmg Derivation:".to_string(), rolled(parts.ranges[0]), note.into(), format!("= {normal:.2}")];
            if normal != crit || parts.crit_chance > 0.0 {
                lines.extend([String::new(), "Crit Dmg Derivation:".into(), rolled(parts.ranges[1]), note.into(), format!("= {crit:.2}")]);
            }
            return lines;
        }
        let is_bleed = self.ailment == DamagingAilment::Bleed;
        let note = if is_bleed {
            "^8min source phys + (max source phys - min source phys) * average bleed roll"
        } else {
            "^8min combined sources + (max combined sources - min combined sources) * average ignite roll"
        };
        // PoB writes the range of a critical hit in both places.
        let range = rolled(parts.ranges[1]);
        let multiplier = |at: usize, of: &str| format!("* {:.2} ^8({name} DoT Multi{of})", parts.dot_multi[at]);
        if normal == crit || parts.crit_chance == 0.0 {
            return vec!["Dmg Derivation:".into(), range, note.into(), multiplier(0, ""), format!("= {normal:.2}")];
        }
        vec![
            "Non-Crit Dmg Derivation:".into(),
            range.clone(),
            note.into(),
            multiplier(0, " for Non-Crit"),
            if is_bleed { format!("= {normal:.0}") } else { format!("= {normal:.2}") },
            String::new(),
            "Crit Dmg Derivation:".into(),
            range,
            note.into(),
            multiplier(1, " for Crit"),
            format!("= {crit:.2}"),
        ]
    }

    fn dps_lines(&self, name: &str) -> Option<Vec<String>> {
        let parts = self.parts;
        let mut lines = self.source_lines(name);
        let (base, total) = (self.base_dps(), self.parts.dps);
        let percent = parts.percent_per_second * 100.0;
        if self.is_poe1() {
            if self.ailment == DamagingAilment::Bleed {
                lines.push(format!("x {:.2} ^8(bleed deals {percent:.0}% per second)", parts.percent_per_second));
                times(&mut lines, parts.magnitude, "ailment effect modifier");
                times(&mut lines, parts.ruthless, "ruthless blow effect modifier");
                times(&mut lines, parts.fist_of_war, "fist of war effect modifier");
                times(&mut lines, parts.warcry, "combined ailment warcry effect modifier");
            } else {
                times(&mut lines, parts.ruthless, "ruthless blow effect modifier");
                lines.push(if self.ailment == DamagingAilment::Ignite {
                    "x 0.9 ^8(ignite deals 90% per second)".into()
                } else {
                    "x 0.30 ^8(poison deals 30% per second)".into()
                });
            }
        } else {
            lines.push(format!("x {:.2} ^8(ailment deals {percent:.0}% per second)", parts.percent_per_second));
            lines.push(format!("x {:.2} ^8(ailment magnitude effect)", parts.magnitude));
        }
        lines.push(format!("= {base:.1}"));
        lines.push(String::new());
        let kind = if self.is_poe1() { name } else { "ailment" };
        lines.push(match (self.is_poe1(), self.ailment) {
            (false, _) => format!("Average DPS for all {name}s:"),
            (true, DamagingAilment::Bleed) => "Total Bleed DPS:".into(),
            (true, DamagingAilment::Ignite) => "Average Ignite DPS:".into(),
            (true, DamagingAilment::Poison) => "Poison DPS:".into(),
        });
        if (base - total).abs() > base.abs() * 1e-12 {
            lines.push(format!("{base:.1} ^8(base damage per second)"));
        }
        if self.is_poe1() {
            times(&mut lines, parts.magnitude, "ailment effect modifier");
        }
        let rate = match (self.is_poe1(), self.ailment) {
            (false, _) => "rate modifier",
            (true, DamagingAilment::Ignite) => "burn rate modifier",
            _ => "damage rate modifier",
        };
        times(&mut lines, parts.rate, rate);
        let stacks = if self.is_poe1() { format!("avg {} stacks", name.to_lowercase()) } else { "avg ailment stacks".into() };
        times(&mut lines, self.active(), &stacks);
        if (self.effect() - 1.0).abs() > 1e-9 {
            lines.push(format!("x {:.3} ^8(effective DPS modifier from enemy debuffs)", self.effect()));
        }
        let over = |uncapped: f64| {
            let extra = uncapped - DPS_CAP;
            format!("{extra:.0} ^8:^7 {:.1}%^8)", extra / DPS_CAP * 100.0)
        };
        if total > DPS_CAP {
            lines.push(format!("= {total:.1} ^8(Uncapped raw {kind} DPS)"));
            lines.push(format!("^8(Raw {kind} DPS is ^xDD0022overcapped ^8by^7 {}", over(total)));
            lines.push(format!("= {} ^8(Capped {kind} DPS)", whole(DPS_CAP)));
        } else {
            lines.push(format!("= {total:.1} ^8per second"));
        }
        let [low, high] = self.extremes();
        lines.push(format!("{:.2}% of Maximum {kind} DPS", total.min(DPS_CAP) / high.min(DPS_CAP) * 100.0));
        lines.extend([String::new(), "DPS Range:".into()]);
        let is_over = [low, high].map(|end| end > DPS_CAP);
        if is_over == [false; 2] {
            lines.push(format!("{low:.0} to {high:.0} ^8({kind} DPS Range)"));
        } else {
            lines.push(format!("{low:.0} to {high:.0} ^8(Uncapped {kind} DPS Range)"));
            for (end, title) in [(low, "Min"), (high, "Max")] {
                if end > DPS_CAP {
                    lines.push(format!("^8(Raw {title} {kind} DPS is ^xDD0022overcapped ^8by^7 {}", over(end)));
                }
            }
            lines.push(format!("{:.0} to {:.0} ^8(Capped {kind} DPS Range)", low.min(DPS_CAP), high.min(DPS_CAP)));
        }
        Some(lines)
    }

    /// The lowest normal and the highest critical hit; PoB leaves the hit's own effects out of the lowest in PoE1.
    fn extremes(&self) -> [f64; 2] {
        let parts = self.parts;
        let [normal, _] = self.portions(self.crit_present());
        let scale = parts.percent_per_second * parts.magnitude * parts.rate * self.active() * self.effect();
        let highest = if parts.chance[1] > 0.0 { parts.ranges[1][1] * parts.dot_multi[1] } else { f64::NAN };
        [parts.ranges[0][0] * parts.dot_multi[0] * normal * scale, highest * scale * self.hit_effects()]
    }

    fn source_lines(&self, name: &str) -> Vec<String> {
        let Strongest { averages, portions } = self.strongest();
        let total = if self.is_poe1() { "Total damage:".to_string() } else { format!("Total base DPS per {name}:") };
        source_lines(averages, portions, self.parts.crit_chance, &total)
    }

    fn of_both_hands(&self, hands: [Option<&AilmentSteps>; 2]) -> Option<Vec<String>> {
        let [main, off] = match hands {
            [Some(main), Some(off)] => [main, off],
            [main, _] => return Some(vec![format!("All ailment stacks comes from {}", if main.is_some() { "Main Hand" } else { "Off Hand" })]),
        }
        .map(|hand| hand.dps.min(DPS_CAP));
        let share = match (self.is_poe1(), self.ailment) {
            (true, DamagingAilment::Bleed) => self.potential(),
            _ => 1.0 / self.parts.max_stacks,
        }
        .min(1.0);
        let [most, least] = [main.max(off) * share, main.min(off) * (1.0 - share)];
        let mut lines = vec![
            String::new(),
            format!("{:.2}% of ailment stacks use maximum damage", share * 100.0),
            format!("Max Damage comes from {}", if main >= off { "Main Hand" } else { "Off Hand" }),
            format!("= {most:.1}"),
        ];
        if share < 1.0 {
            lines.push(format!("{:.2}% of ailment stacks use non-maximum damage", (1.0 - share) * 100.0));
            lines.push(format!("= {least:.1}"));
        }
        lines.extend([String::new(), "Total:".into()]);
        if share < 1.0 {
            lines.push(format!("{most:.1} + {least:.1}"));
        }
        lines.push(format!("= {:.1}", most + least));
        Some(lines)
    }
}

/// Keeps what is left of a division from looking like a modifier.
fn rounded(value: f64) -> f64 {
    (value * 1e9).round() / 1e9
}

pub(super) fn chance_lines([normal, crit]: [f64; 2], crit_chance: f64) -> Vec<String> {
    let [normal, crit] = [normal, crit].map(|chance| rounded(chance * 100.0));
    let mut lines = vec![format!("Chance on Non-crit: {}%", whole(normal)), format!("Chance on Crit: {}%", whole(crit))];
    if normal != crit {
        lines.push("Combined chance:".into());
        lines.push(format!("{} x (1 - {crit_chance:.4}) ^8(chance from non-crits)", whole(normal)));
        lines.push(format!("+ {} x {crit_chance:.4} ^8(chance from crits)", whole(crit)));
        lines.push(format!("= {:.2}", normal * (1.0 - crit_chance) + crit * crit_chance));
    }
    lines
}

/// How normal and critical hits together make the damage an ailment is based on.
pub(super) fn source_lines(averages: [f64; 2], portions: [f64; 2], crit_chance: f64, total: &str) -> Vec<String> {
    if averages[0] == averages[1] || crit_chance == 0.0 {
        return vec![total.into(), format!("{:.1} ^8(source damage)", averages[0])];
    }
    let mut lines = Vec::new();
    let from = [averages[0] * portions[0], averages[1] * portions[1]];
    for (at, title, kind) in [(0, "Non-crits", "non-crits"), (1, "Crits", "crits")] {
        if from[at] > 0.0 {
            lines.push(format!("Damage from {title}:"));
            lines.push(format!("{:.1} ^8(source damage from {kind})", averages[at]));
            lines.push(format!("x {:.3} ^8(portion of instances created by {kind})", portions[at]));
            lines.push(format!("= {:.1}", from[at]));
        }
    }
    if from[0] > 0.0 && from[1] > 0.0 {
        lines.push(total.into());
        lines.push(format!("{:.1} + {:.1}", from[0], from[1]));
        lines.push(format!("= {:.1}", from[0] + from[1]));
    }
    lines
}
