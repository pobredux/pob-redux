//! The item commands of the open build, with their comparisons from the native calculation.

mod bench;
mod calc;
mod models;
mod numbers;
mod slots;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use redux_core::{Build, Result};
use redux_items::bench::Bench;
use redux_items::data::ItemData;
use redux_items::item::Item;
use serde_json::{json, Map, Value};

use super::sidebar::Panel;
use super::{wrong, Answer, Read, Session};
use crate::outputs::CalcedView;
use crate::ReduxEngine;
use calc::{value as number, Calculated};
pub(super) use bench::saved;
pub(super) use numbers::Numbers;

pub(super) const METHODS: &[(&str, Answer)] = &[
    ("item_tooltip", item_tooltip),
    ("item_preview", item_preview),
    ("preview_item", preview_item),
    ("item_outputs", item_outputs),
    ("body_rune_tooltip", body_rune_tooltip),
    ("list_slots", from_items),
    ("get_items", from_items),
    ("item_detail", from_items),
    ("body_runes", from_items),
    ("craft_bases", from_items),
    ("list_affixes", from_items),
    ("item_customization", from_items),
];

/// Modifiers that only item tooltips count.
pub use models::{compare_models, ModelComparison, ModelDifference};

pub(crate) const STATS: &[&str] = &[
    "AdditionalRingSlot", "CannotRecoverLifeOutsideLeech", "EnergyShieldRecoveryRate", "LifeRecoveryRate", "ManaRecoveryRate", "ArcaneArchery", "CharmDuration", "CharmEffect", "FlaskChanceNotConsumeCharges", "FlaskChargesGained", "FlaskChargesGenerated",
    "FlaskChargesGeneratedPerEmptyFlask", "FlaskChargesUsed", "FlaskDuration", "FlaskEffect", "FlaskInstantRecovery", "FlaskLifeRecovery",
    "FlaskLifeRecoveryLowLife", "FlaskLifeRecoveryRate", "FlaskManaRecovery", "FlaskManaRecoveryRate", "FlaskRecoveryRate", "GemAttributeRequirementsSatisfiedByHighestAttribute", "GiantsBlood",
    "GlobalAttributeRequirements", "GlobalGemAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements",
    "IgnoreAttributeRequirements", "IgnoreMainHandStrRequirement", "InstrumentsOfPower", "IronFlaskChargesGeneratedOnWardBreak", "IronFlaskEffect",
    "LifeFlaskAppliesToEnergyShield", "LifeFlaskChargesGained", "LifeFlaskChargesGenerated", "LifeFlaskChargesUsed", "LifeFlaskDoesNotApply",
    "LifeFlaskEffectNotRemoved", "LifeFlaskInstantRecovery", "LordOfTheWilds", "MagicCharmEffect", "MagicTinctureEffect", "MagicUtilityFlaskEffect",
    "ManaFlaskAppliesToLife", "ManaFlaskChargesGained", "ManaFlaskChargesGenerated", "ManaFlaskChargesUsed", "ManaFlaskEffectNotRemoved",
    "ManaFlaskInstantRecovery", "ManaRegenAppliesToFlaskMana", "OmniAttributeRequirements", "OmniscienceRequirements", "SocketRunesOnCharacter",
    "StrengthSatisfiesMeleeWeaponsAndSkills", "TinctureCooldownRecovery", "TinctureEffect", "TinctureManaBurnRate", "TincturesNotInflictManaBurn",
    "UtilityFlaskChargesGenerated", "WayOfTheStonefist",
];

const OUTPUTS: [&str; 42] = [
    "TotalDPS", "Speed", "CritChance", "CritMultiplier", "HitChance", "BleedDPS", "IgniteDPS", "TotalDotDPS", "CombinedDPS", "FullDPS", "FullDotDPS",
    "ManaCost", "LifeCost", "Str", "Dex", "Int", "TotalEHP", "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken",
    "LightningMaximumHitTaken", "ChaosMaximumHitTaken", "Life", "LifeUnreserved", "LifeRegenRecovery", "Mana", "ManaUnreserved", "ManaRegenRecovery",
    "EnergyShield", "EnergyShieldRegenRecovery", "Ward", "Evasion", "Armour", "EffectiveMovementSpeedMod", "FireResist", "ColdResist",
    "LightningResist", "ChaosResist", "ImpaleDPS", "AverageHit", "PoisonDPS", "Spirit",
];

const PREVIEWED: [&str; 17] = [
    "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP", "CombinedDPS", "TotalDPS", "Armour", "Evasion", "FireResist", "ColdResist", "LightningResist",
    "ChaosResist", "Str", "Dex", "Int", "EffectiveMovementSpeedMod",
];

pub(super) fn bench_of(read: &Read, build: &Build, view: &CalcedView) -> Result<Bench> {
    bench::bench(read, build, read.item_data()?, &Numbers::new(read.engine, view, build))
}

impl<'a> Read<'a> {
    pub(super) fn item_data(&self) -> Result<&'a ItemData> {
        self.engine.words().items(self.game())
    }

    /// Everything item commands read of the open build.
    pub(super) fn item_bench(&self) -> Result<Bench> {
        let view = self.engine.sidebar_view()?;
        bench::bench(self, self.build, self.item_data()?, &Numbers::new(self.engine, &view, self.build))
    }
}

/// The open build as the item commands of `redux_items` read it, for a caller that answers them itself.
pub struct ItemState {
    pub bench: Bench,
    build: Arc<Build>,
    view: Arc<CalcedView>,
}

impl ItemState {
    pub fn of(engine: &ReduxEngine, session: &Session) -> Result<Self> {
        let build = engine.current_build()?;
        let read = Read { engine, build: &build, session, method: "", params: &Value::Null };
        Ok(Self { bench: read.item_bench()?, view: engine.sidebar_view()?, build: Arc::new(build) })
    }

    /// The base, increase, multiplier and flag of a modifier name on the character.
    pub fn totals(&self, engine: &ReduxEngine, name: &str) -> (f64, f64, f64, bool) {
        let own = Numbers::new(engine, &self.view, &self.build);
        (own.base(name), own.increased(name), own.more(name), own.flag(name))
    }

    /// The names that item tooltips count.
    pub fn names() -> &'static [&'static str] {
        STATS
    }
}

fn from_items(read: &Read) -> Result<Value> {
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    let answer = redux_items::bench::answer(data, &bench, read.method, read.params).ok_or_else(|| wrong(format!("no item command is called {}", read.method)))?;
    answer.map(|own| own.value).map_err(wrong)
}

fn item_tooltip(read: &Read) -> Result<Value> {
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    tooltip(read, data, &bench, read.params)
}

fn tooltip(read: &Read, data: &ItemData, bench: &Bench, params: &Value) -> Result<Value> {
    let compared = Calculated::new(read, data, bench)?;
    bench.tooltip_row(data, params, Some(&compared)).map_err(wrong)
}

fn item_preview(read: &Read) -> Result<Value> {
    let raw = read.param_text("raw").filter(|raw| !raw.trim().is_empty()).ok_or_else(|| wrong("item text is required"))?;
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    let item = Item::from_raw(data, raw);
    if item.base.is_none() {
        return Err(wrong("unrecognised item text"));
    }
    Ok(json!({
        "tooltip": tooltip(read, data, &bench, &json!({ "raw": raw, "slotName": false, "dbMode": false }))?,
        "slots": bench.preview_slots(data, &item),
        "generation": read.session.generation,
        "rev": read.session.rev,
    }))
}

fn json_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 { json!(value as i64) } else { json!(value) }
}

fn preview_item(read: &Read) -> Result<Value> {
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    let item = bench.previewed(data, read.params).map_err(wrong)?;
    let slot = bench.slot_for(data, &item, read.param_text("slot")).map_err(wrong)?;
    let own = Calculated::new(read, data, &bench)?;
    let build = own.wearing(&slot, Some(&item))?;
    let after = own.panel(&build)?;
    let mut delta = Map::new();
    let mut compare = |name: &str, from: Option<f64>, to: Option<f64>| {
        if let Some((from, to)) = from.zip(to).filter(|(from, to)| (to - from).abs() > 1e-6) {
            delta.insert(name.into(), json!({ "from": json_number(from), "to": json_number(to) }));
        }
    };
    for name in PREVIEWED {
        compare(name, number(&own.now, false, name), number(&after, false, name));
    }
    let or_zero = |panel: &Panel, names: &[&str]| Some(names.iter().find_map(|name| number(panel, false, name)).unwrap_or(0.0));
    let mut always = |name: &str, names: &[&str]| compare(name, or_zero(&own.now, names), or_zero(&after, names));
    always("TotalDotDPS", &["TotalDotDPS"]);
    always("TotalPoisonDPS", &["TotalPoisonDPS", "PoisonDPS"]);
    if own.now.shows_average() || after.shows_average() {
        always("CombinedAvg", &["CombinedAvg"]);
    }
    let needs = &item.requirements;
    let mut short: Vec<String> = needs.level.filter(|level| *level > f64::from(read.build.level)).map(|level| format!("level {level}")).into_iter().collect();
    for (name, need) in [("Dex", needs.dex), ("Int", needs.int), ("Str", needs.str)] {
        if need > number(&after, false, name).unwrap_or(0.0) {
            short.push(format!("{name} {}", need.trunc()));
        }
    }
    Ok(json!({
        "slot": slot,
        "item": item.name,
        "replaces": bench.item_in(&slot).map(|held| &held.name),
        "delta": delta,
        "requirementsShort": short,
        "othersShort": others_short(&own, (&build, &after), &slot),
        "notCounted": item.lines_not_counted(read.is_poe2()),
    }))
}

struct Need {
    needed: f64,
    have: f64,
}

/// What each worn PoE2 item asks for, by slot and attribute.
fn needs(own: &Calculated, build: &Build, panel: &Panel) -> BTreeMap<(String, &'static str), Need> {
    let numbers = own.numbers(panel, build);
    let mut out = BTreeMap::new();
    if !own.read.is_poe2() || numbers.flag("IgnoreAttributeRequirements") {
        return out;
    }
    let of_items = numbers.scaled(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements"]);
    let of_weapons = numbers.scaled(&["GlobalAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements"]);
    let (no_main_hand, by_strength) = (numbers.flag("IgnoreMainHandStrRequirement"), numbers.flag("StrengthSatisfiesMeleeWeaponsAndSkills"));
    let have = |name: &str| number(panel, false, name).unwrap_or(0.0);
    for (slot, item) in build.equipped_items().into_iter().filter_map(|(slot, worn)| Some((slot, own.bench.items.get(&i64::from(worn.id))?))) {
        if slot == "Gloves" && own.bench.facts.stonefist {
            continue;
        }
        let Some(base) = &item.base else { continue };
        let is_weapon = base.has("weapon");
        let is_melee = is_weapon && own.data.rest.get("weaponTypes").get(&base.kind).get("melee").truthy();
        let asked = &item.requirements;
        for (name, need) in [("Str", asked.str_mod), ("Dex", asked.dex_mod), ("Int", asked.int_mod)] {
            if need <= 0.0 || no_main_hand && name == "Str" && slot == "Weapon 1" {
                continue;
            }
            let have = if by_strength && is_melee && name != "Str" { have(name).max(have("Str")) } else { have(name) };
            out.insert((slot.to_string(), name), Need { needed: (need * if is_weapon { of_weapons } else { of_items }).floor(), have });
        }
    }
    out
}

/// The worn items whose requirements the changed build stops meeting.
fn others_short(own: &Calculated, (build, after): (&Build, &Panel), changed: &str) -> Vec<Value> {
    let short = |need: &Need| need.needed > need.have;
    let before: BTreeSet<_> = needs(own, &own.build, &own.now).into_iter().filter(|(_, need)| short(need)).map(|(key, _)| key).collect();
    let now = needs(own, build, after).into_iter().filter(|(key, need)| key.0 != changed && short(need) && !before.contains(key));
    now.map(|((slot, name), need)| {
        json!({ "item": own.bench.item_in(&slot).map(|item| &item.name), "slot": slot, "attribute": name, "required": json_number(need.needed), "have": json_number(need.have) })
    })
    .collect()
}

fn item_outputs(read: &Read) -> Result<Value> {
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    let own = Calculated::new(read, data, &bench)?;
    let stats = |panel: &Panel, minion: bool| -> Value {
        let row = OUTPUTS.iter().map(|name| (name.to_string(), number(panel, minion, name).map_or(Value::Null, json_number)));
        Value::Object(row.collect())
    };
    let both = |panel: &Panel| json!({ "player": stats(panel, false), "minion": panel.has_minion().then(|| stats(panel, true)) });
    let open = |name: &str| bench.slot(name).filter(|slot| !slot.inactive && (slot.weapon_set.is_some() || slot.shown));
    let swaps: Vec<(String, Option<&str>)> = match read.params["swaps"].as_array() {
        Some(own) => own.iter().map(|swap| (swap["slot"].as_str().unwrap_or_default().to_string(), swap["raw"].as_str())).collect(),
        None => bench.slots.iter().filter(|slot| slot.item != 0 && open(&slot.name).is_some()).map(|slot| (slot.name.clone(), None)).collect(),
    };
    let (mut outputs, mut skipped) = (Vec::new(), Vec::new());
    for (slot, raw) in swaps {
        let item = raw.map(|raw| Item::from_raw(data, raw));
        if open(&slot).is_none() || item.as_ref().is_some_and(|item| !bench.takes(data, item, &slot)) {
            skipped.push(slot);
            continue;
        }
        let after = own.panel(&own.wearing(&slot, item.as_ref())?)?;
        outputs.push(json!({ "slot": slot, "raw": item.map(|item| item.text(data)), "stats": both(&after) }));
    }
    Ok(json!({ "base": both(&own.now), "outputs": outputs, "skipped": skipped, "fullDps": number(&own.now, false, "FullDPS").is_some() }))
}

fn body_rune_tooltip(read: &Read) -> Result<Value> {
    let (data, bench) = (read.item_data()?, read.item_bench()?);
    let slot = read.param_text("slot").unwrap_or_default();
    let worn = bench.body_sockets.get(slot).ok_or_else(|| wrong(format!("no body rune socket called {slot}; the sockets need Runic Meridians allocated")))?;
    let rune = read.param_text("name").unwrap_or("None");
    let mut out = redux_items::bench::body_rune_text(data, slot, rune).ok_or_else(|| wrong("rune does not fit this socket"))?;
    if rune != worn {
        let build = read.settled();
        let mut changed = build.clone();
        let set = build.active_item_set_ref().map(|set| set.id);
        for set in changed.item_sets.iter_mut().filter(|own| Some(own.id) == set) {
            set.body_runes.retain(|(own, _)| own != slot);
            set.body_runes.push((slot.into(), rune.into()));
        }
        let (now, after) = (Panel::new(read, &build)?, Panel::new(read, &changed)?);
        let lines = super::comparison::rows_between(&now, &after, "\n^7Adding this mod will give: ");
        if let Some(own) = out["lines"].as_array_mut() {
            own.extend(lines);
        }
    }
    Ok(out)
}
