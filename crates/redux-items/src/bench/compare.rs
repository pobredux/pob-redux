use std::cmp::Ordering;

use super::tooltip::{rarity_colour, stat, whole, Tooltip, TIP};
use super::{base_weapon_slot, Bench, Fit, Slot};
use crate::data::ItemData;
use crate::item::{Item, Stats};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Total {
    Base,
    Increased,
    More,
}

pub enum Trial<'a> {
    /// The item in a slot, or the slot left empty.
    Worn { slot: &'a Slot, item: Option<&'a Item> },
    /// A flask, charm or tincture that changes between active and inactive.
    Switched(&'a Item),
}

/// The build with one change: the numbers that order the slots, and the lines of the stats that moved.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub full_dps: Option<f64>,
    pub combined_dps: Option<f64>,
    pub effective_life: Option<f64>,
    /// None when the main skill has no minion.
    pub minion: Option<Vec<String>>,
    pub player: Vec<String>,
}

/// What an item's comparison reads of the calculated build.
pub trait Calculation {
    fn total(&self, kind: Total, name: &str) -> f64;
    fn flag(&self, name: &str) -> bool;
    fn stat(&self, name: &str) -> f64;
    fn always_full_life(&self) -> bool;
    fn active(&self, item: &Item) -> bool;
    fn with(&self, change: Trial) -> Result<Outcome, String>;
}

struct Row<'a> {
    slot: &'a Slot,
    worn: Option<&'a Item>,
    same_unique: bool,
    outcome: Outcome,
}

fn unique(item: &Item) -> bool {
    item.rarity == "UNIQUE" || item.rarity == "RELIC"
}

fn percent(value: f64) -> f64 {
    1.0 + value / 100.0
}

fn signed(value: f64) -> String {
    let text = whole(value);
    if text.starts_with('-') {
        text
    } else {
        format!("+{text}")
    }
}

fn add_changes(out: &mut Tooltip, mut header: String, outcome: &Outcome) {
    let mut add = |header: &str, lines: &[String]| {
        if !lines.is_empty() {
            out.add(14.0, header, None);
        }
        lines.iter().for_each(|line| out.add(14.0, line, None));
    };
    if let Some(minion) = &outcome.minion {
        add(&format!("{header}\n^7Minion:"), minion);
        header = if minion.is_empty() { format!("{header}\n^7Player:") } else { "^7Player:".into() };
    }
    add(&header, &outcome.player);
}

impl Bench {
    /// PoB's comparison of an item with the build, at the end of its tooltip. `own` is the item's number in the build.
    pub(super) fn add_comparison(&self, data: &ItemData, out: &mut Tooltip, item: &Item, own: Option<i64>, slot: Option<&Slot>, calc: &dyn Calculation) -> Result<(), String> {
        let Some(base) = &item.base else {
            return Ok(());
        };
        let switched = ["flask", "charm", "tincture"].into_iter().find(|kind| base.has(kind));
        if let Some(kind) = switched {
            let lines = match kind {
                "flask" => self.flask_use(data, item, calc),
                "charm" => charm_use(item, calc),
                _ => tincture_use(item, calc),
            };
            if !lines.is_empty() {
                out.add(14.0, format!("^7Effective {kind} stats:"), None);
                lines.iter().for_each(|line| out.add(14.0, line, None));
            }
            let change = if calc.active(item) { "Deactivating" } else { "Activating" };
            add_changes(out, format!("^7{change} this {kind} will give you:"), &calc.with(Trial::Switched(item))?);
            return Ok(());
        }
        out.add(14.0, format!("{TIP}Tip: Press Ctrl+D in the Items tab to disable the display of stat differences."), None);
        let compared = |slot| self.compared(item, own, slot, calc);
        let mut rows;
        if let Some(slot) = slot {
            let set = self.facts.used_weapon_set.unwrap_or(self.weapon_set);
            let slot = match slot.weapon_set.filter(|_| data.is_poe2()) {
                Some(_) => self.slot(&weapon_set_slot(&slot.name, set)),
                None => Some(slot),
            };
            rows = slot.map(compared).transpose()?.into_iter().collect();
        } else {
            rows = self.slots.iter().filter(|s| self.compares(data, item, s)).map(compared).collect::<Result<Vec<_>, _>>()?;
            let same = rows.iter().filter(|r| r.same_unique && item.limit.is_some()).count();
            if item.limit == Some(same as f64) {
                rows.retain(|r| r.same_unique);
            } else {
                rows.sort_by(|a, b| order(item, a, b));
            }
        }
        for row in &rows {
            let label = row.slot.label.as_deref().unwrap_or(&row.slot.name);
            let header = match row.worn {
                Some(_) if own == Some(row.slot.item) => format!("^7Removing this item from {label} will give you:"),
                Some(worn) => format!("^7Equipping this item in {label} will give you:\n(replacing {}{}^7)", rarity_colour(&worn.rarity), worn.name),
                None => format!("^7Equipping this item in {label} will give you:"),
            };
            add_changes(out, header, &row.outcome);
        }
        Ok(())
    }

    fn compares(&self, data: &ItemData, item: &Item, slot: &Slot) -> bool {
        let poe2 = data.is_poe2();
        let set = self.facts.used_weapon_set.filter(|_| poe2).unwrap_or(self.weapon_set);
        let open = !slot.inactive && slot.weapon_set.is_none_or(|own| own == set) && (slot.shown || poe2 && slot.weapon_set.is_some());
        open && Fit::item(item).is_some_and(|fit| self.fits(data, fit, &slot.name))
    }

    fn compared<'a>(&'a self, item: &Item, own: Option<i64>, slot: &'a Slot, calc: &dyn Calculation) -> Result<Row<'a>, String> {
        let worn = self.items.get(&slot.item);
        let removed = worn.is_some() && own == Some(slot.item);
        let outcome = calc.with(Trial::Worn { slot, item: (!removed).then_some(item) })?;
        Ok(Row { slot, worn, same_unique: unique(item) && worn.is_some_and(|w| w.name == item.name), outcome })
    }

    fn flask_use(&self, data: &ItemData, item: &Item, calc: &dyn Calculation) -> Vec<String> {
        let poe2 = data.is_poe2();
        let increased = |name: &str| calc.total(Total::Increased, name);
        let sum = |name: &str| calc.total(Total::Base, name);
        let own = |key: &str| stat(&item.flask, key).unwrap_or(0.0);
        let restores = |what: &str| item.base.as_ref().is_some_and(|b| b.raw.get("flask").has(what));
        let (life, mana) = (restores("life"), restores("mana"));
        let (life_kept, mana_kept) = (life && kept(item, calc, "life", "Life"), mana && kept(item, calc, "mana", "Mana"));
        let iron = !poe2 && item.base_name.as_deref() == Some("Iron Flask");
        let mut out = Vec::new();
        let duration = increased("FlaskDuration");
        let mut effect = increased("FlaskEffect");
        if iron {
            effect += increased("IronFlaskEffect");
        }
        if !poe2 && item.rarity == "MAGIC" && !life && !mana {
            effect += increased("MagicUtilityFlaskEffect");
        }
        let mut lasts = own("duration") * percent(duration);
        if life {
            let time = life_recovery(&mut out, poe2, &item.flask, effect, duration, calc);
            if life_kept {
                lasts = time;
            }
        }
        if mana {
            let time = mana_recovery(&mut out, poe2, &item.flask, effect, duration, calc);
            if mana_kept && !life_kept {
                lasts = time;
            }
        }
        if !poe2 && !life && !mana && duration != 0.0 {
            out.push(format!("^8Flask effect duration: ^7{:.1}0s", own("duration") * percent(duration)));
        }
        let effect = percent(own("effectInc") + effect);
        if effect != 1.0 {
            out.push(format!("^8Flask effect modifier: ^7{}%", signed(effect * 100.0 - 100.0)));
        }
        let kinds = |name: &str, kind: Total| {
            let part = |on: bool, own: &str| if on { calc.total(kind, &format!("{own}{name}")) } else { 0.0 };
            part(life, "LifeFlask") + part(mana, "ManaFlask")
        };
        let mut used = increased("FlaskChargesUsed");
        let mut gained = increased("FlaskChargesGained");
        if poe2 {
            used += kinds("ChargesUsed", Total::Increased);
            gained += own("gainInc") + kinds("ChargesGained", Total::Increased);
        }
        if used != 0.0 {
            let (each, most) = ((own("chargesUsed") * percent(used)).floor(), own("chargesMax"));
            out.push(format!("^8Charges used: ^7{} ^8of ^7{} ^8(^7{} ^8uses)", whole(each), whole(most), whole((most / each).floor())));
        }
        let gain = own("gainMod") * percent(gained);
        if gain != 1.0 {
            out.push(format!("^8Charge gain modifier: ^7{}%", signed(gain * 100.0 - 100.0)));
        }
        let mut made = sum("FlaskChargesGenerated") + kinds("ChargesGenerated", Total::Base);
        let mut for_empty = 0.0;
        if poe2 {
            made += own("gainBase");
        } else {
            if !life && !mana {
                made += sum("UtilityFlaskChargesGenerated");
            }
            let empty = self.slots.iter().filter(|s| s.name.starts_with("Flask") && s.item == 0).count();
            for_empty = sum("FlaskChargesGeneratedPerEmptyFlask") * empty as f64 * gain;
        }
        made *= gain;
        if made + for_empty > 0.0 {
            out.push(format!("^8Charges generated: ^7{:.2}^8 per second", made + for_empty));
        }
        let on_break = if iron { sum("IronFlaskChargesGeneratedOnWardBreak") * gain } else { 0.0 };
        if on_break > 0.0 {
            out.push(format!("^8Charges generated on Ward Break: ^7{on_break:.2}"));
        }
        let free = sum("FlaskChanceNotConsumeCharges").min(100.0);
        if free != 0.0 {
            out.push(format!("^8Chance to not consume charges: ^7{}%", whole(free)));
        }
        let uses = own("chargesUsed") * percent(used);
        if (!life && !mana || life_kept || mana_kept) && uses > 0.0 && lasts > 0.0 {
            let average = (made + for_empty) * lasts;
            let least = if poe2 { average } else { (lasts - lasts % 3.0) * made + (lasts - lasts % 5.0) * for_empty };
            let least = (least / uses * 100.0).min(100.0);
            out.push(if least < 100.0 && free < 100.0 {
                let average = (average / (uses * (100.0 - free) / 100.0) * 100.0).min(100.0);
                format!("^8Flask uptime: ^7{}%^8 average, ^7{}%^8 minimum", whole(average), whole(least))
            } else {
                "^8Flask uptime: ^7100%^8".into()
            });
        }
        out
    }
}

fn kept(item: &Item, calc: &dyn Calculation, key: &str, name: &str) -> bool {
    item.flask.get(&format!("{key}EffectNotRemoved")).is_some_and(|v| v.truthy()) || calc.flag(&format!("{name}FlaskEffectNotRemoved"))
}

fn weapon_set_slot(name: &str, set: u32) -> String {
    let mut own = base_weapon_slot(name);
    let suffix = ["", " Swap", " Set 3"].get(set.saturating_sub(1) as usize).copied().unwrap_or("");
    if own.starts_with("Weapon ") && own.is_char_boundary(8) {
        own.insert_str(8.min(own.len()), suffix);
    }
    own
}

fn order(item: &Item, a: &Row, b: &Row) -> Ordering {
    let similar = |row: &Row| {
        let Some(worn) = row.worn else {
            return false;
        };
        let bases = item.base.as_ref().zip(worn.base.as_ref());
        let same_base = !unique(item) && !unique(worn) && bases.is_some_and(|(x, y)| x.kind == y.kind && x.sub_type == y.sub_type);
        same_base || row.same_unique
    };
    let higher = |x: Option<f64>, y: Option<f64>| x.zip(y).and_then(|(x, y)| y.partial_cmp(&x)).unwrap_or(Ordering::Equal);
    ((b.slot.item == 0).cmp(&(a.slot.item == 0)))
        .then_with(|| similar(b).cmp(&similar(a)))
        .then_with(|| higher(a.outcome.full_dps, b.outcome.full_dps))
        .then_with(|| higher(a.outcome.combined_dps, b.outcome.combined_dps))
        .then_with(|| higher(a.outcome.effective_life, b.outcome.effective_life))
        .then_with(|| a.slot.label.as_ref().zip(b.slot.label.as_ref()).map_or(Ordering::Equal, |(x, y)| y.cmp(x)))
        .then_with(|| b.slot.name.cmp(&a.slot.name))
}

fn recovered(name: &str, instant: f64, gradual: f64, time: f64) -> String {
    format!("^8{name} recovered: ^7{} ^8(^7{}^8 instantly, plus ^7{} ^8over^7 {time:.2}s^8)", whole(instant + gradual), whole(instant), whole(gradual))
}

fn at_once(name: &str, amount: f64) -> String {
    format!("^8{name} recovered: ^7{} ^8instantly", whole(amount))
}

fn over_time(name: &str, amount: f64, time: f64) -> String {
    format!("^8{name} recovered: ^7{} ^8over ^7{time:.2}s", whole(amount))
}

fn life_recovery(out: &mut Vec<String>, poe2: bool, flask: &Stats, effect: f64, duration: f64, calc: &dyn Calculation) -> f64 {
    let increased = |name: &str| calc.total(Total::Increased, name);
    let own = |key: &str| stat(flask, key).unwrap_or(0.0);
    let mut instant = own("instantPerc") + calc.total(Total::Base, "LifeFlaskInstantRecovery");
    let mut time = own("duration") * percent(duration) / percent(increased("FlaskRecoveryRate")) / percent(increased("FlaskLifeRecoveryRate"));
    if poe2 {
        instant += calc.total(Total::Base, "FlaskInstantRecovery");
    } else {
        time /= calc.total(Total::More, "FlaskLifeRecoveryRate");
    }
    let low = calc.total(Total::More, "FlaskLifeRecoveryLowLife");
    let low = if low > 1.0 { (low - 1.0) / percent(effect) + 1.0 } else { 1.0 };
    let (inc, more) = (percent(increased("FlaskLifeRecovery")), calc.total(Total::More, "FlaskLifeRecovery"));
    let inst = own("lifeBase") * instant / 100.0 * inc * more * percent(effect) * low;
    let base = own("lifeBase") * (1.0 - instant / 100.0) * inc * more * percent(effect) * percent(duration) * low;
    let (grad, shield) = (base * calc.stat("LifeRecoveryRateMod"), base * calc.stat("EnergyShieldRecoveryRateMod"));
    if !(poe2 && calc.flag("LifeFlaskDoesNotApply")) {
        if own("lifeAdditional") > 0.0 && !calc.always_full_life() {
            let more = own("lifeAdditional") / 100.0 * own("lifeTotal") * calc.stat("LifeRecoveryRateMod");
            let during = time / 10.0 * more;
            let (rest_time, rest) = (10.0 - time, more - during);
            let after = format!("^8, and an additional ^7{} ^8over subsequent ^7{rest_time:.2}s^8)", whole(rest));
            if inst > 0.0 && grad > 0.0 {
                out.push(format!(
                    "^8Life recovered: ^7{} ^8(^7{}^8 instantly, plus ^7{} ^8over^7 {time:.2}s{after}",
                    whole(inst + grad + more),
                    whole(inst),
                    whole(grad + during)
                ));
            } else if inst > 0.0 {
                time = 0.0;
                out.push(format!("^8Life recovered: ^7{} ^8(^7{}^8 instantly, and an additional ^7{} ^8over ^710.00s^8)", whole(inst + more), whole(inst), whole(more)));
            } else {
                out.push(format!("^8Life recovered: ^7{} ^8(^7{} ^8over ^7{time:.2}s{after}", whole(grad + more), whole(grad + during)));
            }
        } else if inst > 0.0 && grad > 0.0 {
            out.push(recovered("Life", inst, grad, time));
        } else if inst + grad != own("lifeTotal") || inst == 0.0 && time != own("duration") {
            if inst > 0.0 {
                time = 0.0;
                out.push(at_once("Life", inst));
            } else if grad > 0.0 {
                out.push(over_time("Life", grad, time));
            }
        }
    }
    if calc.flag("LifeFlaskAppliesToEnergyShield") {
        if inst > 0.0 && shield > 0.0 {
            out.push(recovered("Energy Shield", inst, shield, time));
        } else if inst > 0.0 && shield == 0.0 {
            out.push(at_once("Energy Shield", inst));
        } else if inst == 0.0 && shield > 0.0 {
            out.push(over_time("Energy Shield", shield, time));
        }
    }
    time
}

fn mana_recovery(out: &mut Vec<String>, poe2: bool, flask: &Stats, effect: f64, duration: f64, calc: &dyn Calculation) -> f64 {
    let increased = |name: &str| calc.total(Total::Increased, name);
    let own = |key: &str| stat(flask, key).unwrap_or(0.0);
    let mut inc = increased("FlaskManaRecovery");
    let mut instant = own("instantPerc") + calc.total(Total::Base, "ManaFlaskInstantRecovery");
    let mut more = 1.0;
    if poe2 {
        if calc.flag("ManaRegenAppliesToFlaskMana") {
            inc += increased("ManaRegen");
        }
        instant += calc.total(Total::Base, "FlaskInstantRecovery");
        more = calc.total(Total::More, "FlaskManaRecovery");
    }
    let inst = own("manaBase") * instant / 100.0 * percent(inc) * more * percent(effect);
    let base = own("manaBase") * (1.0 - instant / 100.0) * percent(inc) * more * percent(effect) * percent(duration);
    let (grad, life) = (base * calc.stat("ManaRecoveryRateMod"), base * calc.stat("LifeRecoveryRateMod"));
    let mut time = own("duration") * percent(duration) / percent(increased("FlaskRecoveryRate")) / percent(increased("FlaskManaRecoveryRate"));
    if inst > 0.0 && grad > 0.0 {
        out.push(recovered("Mana", inst, grad, time));
    } else if inst + grad != own("manaTotal") || inst == 0.0 && time != own("duration") {
        if inst > 0.0 {
            time = 0.0;
            out.push(at_once("Mana", inst));
        } else if grad > 0.0 {
            out.push(over_time("Mana", grad, time));
        }
    }
    if calc.flag("ManaFlaskAppliesToLife") && life > 0.0 {
        out.push(over_time("Life", life, time));
    }
    time
}

fn charm_use(item: &Item, calc: &dyn Calculation) -> Vec<String> {
    let increased = |name: &str| calc.total(Total::Increased, name);
    let own = |key: &str| stat(&item.charm, key).unwrap_or(0.0);
    let mut out = Vec::new();
    let magic = if item.rarity == "MAGIC" { increased("MagicCharmEffect") } else { 0.0 };
    let effect = percent(own("effectInc") + (increased("CharmEffect") + magic)) * percent(item.quality.unwrap_or(0.0));
    if effect != 1.0 {
        out.push(format!("^8Charm effect modifier: ^7{}%", signed(effect * 100.0 - 100.0)));
    }
    let duration = increased("CharmDuration");
    if duration != 0.0 {
        out.push(format!("^8Charm effect duration: ^7{:.1}0s", own("duration") * percent(duration)));
    }
    out
}

fn tincture_use(item: &Item, calc: &dyn Calculation) -> Vec<String> {
    let increased = |name: &str| calc.total(Total::Increased, name);
    let own = |key: &str| stat(&item.tincture, key).unwrap_or(0.0);
    let mut out = Vec::new();
    let magic = if item.rarity == "MAGIC" { increased("MagicTinctureEffect") } else { 0.0 };
    let effect = percent(own("effectInc") + (increased("TinctureEffect") + magic)) * percent(item.quality.unwrap_or(0.0));
    if effect != 1.0 {
        out.push(format!("^8Tincture effect modifier: ^7{}%", signed(effect * 100.0 - 100.0)));
    }
    let burn = own("manaBurn") / percent(increased("TinctureManaBurnRate")) / calc.total(Total::More, "TinctureManaBurnRate");
    out.push(format!("^8Mana Burn Inflicted Every Second: ^7{:.2}", 1.0 / burn));
    let none = calc.total(Total::Base, "TincturesNotInflictManaBurn").min(100.0);
    if none != 0.0 {
        out.push(format!("^8Chance to not inflict Mana Burn: ^7{}%", whole(none)));
    }
    let wait = item.base.as_ref().map_or(0.0, |b| b.num("tincture", "cooldown"));
    out.push(format!("^8Tincture Cooldown when deactivated: ^7{:.2}^8 seconds", wait / percent(increased("TinctureCooldownRecovery") + own("cooldownInc"))));
    out
}
