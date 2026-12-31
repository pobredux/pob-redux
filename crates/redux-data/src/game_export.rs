//! Reads the folder that `ggpk-explorer export-pob` writes from the game files.

use std::path::Path;

use redux_core::Game;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::affix_tags::affixes_in;
use crate::mod_cache::LuaVal;
use crate::skills::plain_letters;
use crate::stored::read;
use crate::timeless::passives_of;
use crate::{Affix, GemInfo, GrantedEffectDef, ItemBaseDef, MinionDef, MonsterLevels, Result, RuneIndex, SkillLevelDef, StatSetDef, TimelessPassives};

/// What the game files say, in the shape the engine reads.
#[derive(Debug)]
pub struct GameExport {
    pub bases: Vec<ItemBaseDef>,
    pub cluster_notable_order: FxHashMap<String, u32>,
    pub runes: RuneIndex,
    pub equipment_affixes: Vec<Affix>,
    pub other_affixes: Vec<Affix>,
    pub passives: TimelessPassives,
    pub gems: Vec<GemInfo>,
    pub skills: Vec<GrantedEffectDef>,
    pub minions: Vec<MinionDef>,
    pub monster_levels: MonsterLevels,
    pub line_numbers: Vec<LineNumbers>,
}

/// How the game rolls and shows each number of a modifier line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LineNumbers {
    pub line: String,
    pub numbers: Vec<(bool, Vec<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Named {
    id: String,
    #[serde(default)]
    name: String,
}

/// The export names PoE 2 bases, and PoB keys them by id; a name that several bases share says nothing about which one it is.
fn single_ids(bases: Vec<Named>) -> FxHashMap<String, String> {
    let mut ids: FxHashMap<String, Vec<String>> = FxHashMap::default();
    let worn = |id: &str| !["/Gems/", "/Gem/", "/Currency/", "/Hideout", "/Microtransaction"].iter().any(|part| id.contains(part));
    for base in bases.into_iter().filter(|base| worn(&base.id)) {
        ids.entry(base.name).or_default().push(base.id);
    }
    ids.into_iter().filter_map(|(name, mut ids)| Some((name, ids.pop().filter(|_| ids.is_empty())?))).collect()
}

const QUARTERSTAFF: &str = "Quarterstaff";

type Fields = Map<String, Value>;
type Rows = Vec<(String, Fields)>;

impl GameExport {
    /// `tables` is a folder from `ggpk-explorer export-tables` with ActiveSkillType and BaseItemTypes.
    pub fn read(game: Game, folder: &Path, tables: &Path) -> Result<Self> {
        let source = Source(folder);
        let types: Vec<Named> = read(&tables.join("ActiveSkillType.json"))?;
        let types: FxHashMap<u32, &str> = types.iter().zip(1..).map(|(kind, number)| (number, kind.id.as_str())).collect();
        let ids = if game == Game::Poe2 { single_ids(read(&tables.join("BaseItemTypes.json"))?) } else { FxHashMap::default() };
        let passives: Value = read(&folder.join("TimelessJewelData/LegionPassives.json"))?;
        let misc = source.file("Misc")?;
        let shield_per_life = if game == Game::Poe1 { misc["gameConstants"]["EnergyShieldRatioOfLife"].as_f64().unwrap_or(100.0) } else { 100.0 };
        let mut minions: Vec<MinionDef> = rows(source.file("Minions")?).into_iter().map(|row| minion(game, shield_per_life, row)).collect();
        let spectres = rows(source.file("Spectres")?).into_iter();
        minions.extend(spectres.map(|row| MinionDef { limit: Some("ActiveSpectreLimit".into()), ..minion(game, shield_per_life, row) }));
        let table = |name: &str| numbers(misc.get(name));
        let clusters = source.optional("ClusterJewels")?;
        let orders = clusters.get("notableSortOrder").and_then(Value::as_object);
        let affixes = |files: &[&str]| -> Result<Vec<Affix>> {
            let files = files.iter().map(|file| Ok(affixes_in(LuaVal::from(&source.optional(file.trim_end_matches(".lua"))?))));
            Ok(files.collect::<Result<Vec<_>>>()?.concat())
        };
        Ok(Self {
            bases: source.folder("Bases")?.into_iter().map(|row| base(game, &ids, row)).filter(|base| game == Game::Poe1 || base.id != base.name).collect(),
            cluster_notable_order: orders.into_iter().flatten().filter_map(|(name, order)| Some((name.to_ascii_lowercase(), order.as_u64()? as u32))).collect(),
            runes: RuneIndex::from_table(LuaVal::from(&source.optional("ModRunes")?)),
            equipment_affixes: affixes(&[crate::affix_tags::EQUIPMENT_FILE])?,
            other_affixes: affixes(&crate::affix_tags::OTHER_FILES)?,
            passives: passives_of(LuaVal::from(&passives)),
            gems: rows(source.file("Gems")?).into_iter().map(gem).collect(),
            skills: source.folder("Skills")?.into_iter().map(|row| skill(&types, row)).collect(),
            minions,
            monster_levels: MonsterLevels {
                damage: table("monsterDamageTable"),
                ally_damage: table("monsterAllyDamageTable"),
                life: ["", "2", "3"].map(|own| table(&format!("monsterLifeTable{own}"))),
                ally_life: table("monsterAllyLifeTable"),
                armour: table("monsterArmourTable"),
                evasion: table("monsterEvasionTable"),
            },
            line_numbers: entries(source.file("ModScalability")?).map(|(line, own)| LineNumbers { line: line.replace('\n', " "), numbers: items(Some(&own)).map(line_number).collect() }).collect(),
        })
    }
}

struct Source<'a>(&'a Path);

impl Source<'_> {
    fn file(&self, name: &str) -> Result<Value> {
        read(&self.0.join(format!("{name}.json")))
    }

    fn optional(&self, name: &str) -> Result<Value> {
        if self.0.join(format!("{name}.json")).is_file() { self.file(name) } else { Ok(Value::Null) }
    }

    fn folder(&self, name: &str) -> Result<Rows> {
        let mut files: Vec<_> = std::fs::read_dir(self.0.join(name))?.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
        files.retain(|path| {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            file.ends_with(".json") && !file.ends_with(".min.json") && file != "SkillAssets.json"
        });
        files.sort();
        let files = files.iter().map(|path| Ok(rows(read(path)?)));
        Ok(files.collect::<Result<Vec<Rows>>>()?.into_iter().flatten().collect())
    }
}

fn entries(value: Value) -> impl Iterator<Item = (String, Value)> {
    let fields = if let Value::Object(fields) = value { fields } else { Map::new() };
    fields.into_iter()
}

fn rows(value: Value) -> Rows {
    entries(value).filter_map(|(id, row)| if let Value::Object(fields) = row { Some((id, fields)) } else { None }).collect()
}

fn items(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    value.and_then(Value::as_array).into_iter().flatten()
}

fn numbers(value: Option<&Value>) -> Vec<f64> {
    items(value).filter_map(Value::as_f64).collect()
}

fn names(value: Option<&Value>) -> Vec<String> {
    items(value).filter_map(Value::as_str).map(str::to_string).collect()
}

/// The names in a list, or the ones a table sets to true.
fn set_names(value: Option<&Value>) -> Vec<String> {
    let set = value.and_then(Value::as_object).into_iter().flatten();
    names(value).into_iter().chain(set.filter(|(_, on)| **on == Value::Bool(true)).map(|(name, _)| name.clone())).collect()
}

fn text(row: &Fields, name: &str) -> Option<String> {
    row.get(name)?.as_str().map(str::to_string)
}

fn number(row: &Fields, name: &str) -> Option<f64> {
    row.get(name)?.as_f64()
}

fn is_set(row: &Fields, name: &str) -> bool {
    row.get(name) == Some(&Value::Bool(true))
}

fn line_number(entry: &Value) -> (bool, Vec<String>) {
    (entry["isScalable"] == Value::Bool(true), names(entry.get("formats")))
}

/// The export's `type`, which PoE 2 1.0 split up for shields and quarterstaves and renamed for trap tools.
fn class_name(game: Game, row: &Fields) -> String {
    let (kind, sub) = (text(row, "type").unwrap_or_default(), text(row, "subType"));
    if game == Game::Poe1 {
        return kind;
    }
    match (kind.as_str(), sub.as_deref()) {
        ("TrapTool", _) => "Trap",
        ("Staff", Some("Warstaff")) => QUARTERSTAFF,
        ("Shield", Some("Evasion")) => "Buckler",
        ("Shield", Some("Armour/Evasion")) => "Targe",
        ("Shield", Some("Armour/Energy Shield")) => "Crest Shield",
        ("Shield", _) => "Tower Shield",
        _ => return kind,
    }
    .to_string()
}

fn base(game: Game, ids: &FxHashMap<String, String>, (name, row): (String, Fields)) -> ItemBaseDef {
    let part = |name: &str| row.get(name).and_then(Value::as_object);
    let of = |part: Option<&Fields>, name: &str| part.and_then(|part| number(part, name));
    let (req, armour, weapon, flask) = (part("req"), part("armour"), part("weapon"), part("flask"));
    let defence = |name: &str| {
        let whole = |value: f64| value.round() as u32;
        let fixed = of(armour, name).map(|value| (whole(value), whole(value)));
        fixed.or_else(|| Some((whole(of(armour, &format!("{name}BaseMin"))?), whole(of(armour, &format!("{name}BaseMax"))?))))
    };
    let slower = of(armour, "MovementPenalty").unwrap_or(0.0);
    ItemBaseDef {
        item_class: class_name(game, &row),
        req_level: of(req, "level").unwrap_or(0.0) as u32,
        req_str: of(req, "str").unwrap_or(0.0) as u32,
        implicits: text(&row, "implicit").map(|lines| lines.split('\n').map(str::to_string).collect()).unwrap_or_default(),
        armour: defence("Armour"),
        evasion: defence("Evasion"),
        energy_shield: defence("EnergyShield"),
        ward: of(armour, "Ward"),
        phys_min: of(weapon, "PhysicalMin"),
        phys_max: of(weapon, "PhysicalMax"),
        innate_damage: ["Fire", "Cold", "Lightning", "Chaos"].map(|kind| ["Min", "Max"].map(|end| of(weapon, &format!("{kind}{end}")).unwrap_or(0.0))),
        crit_chance: of(weapon, "CritChanceBase"),
        attack_rate: of(weapon, "AttackRateBase"),
        reload_time: of(weapon, "ReloadTimeBase"),
        block: of(armour, "BlockChance").map(|chance| chance.round() as u32),
        movement_penalty: if game == Game::Poe2 { slower * 100.0 } else { slower },
        spirit: number(&row, "spirit"),
        grants_without_reservation: is_set(&row, "grantedSkillsHaveNoReservation"),
        flask_buffs: names(flask.and_then(|flask| flask.get("buff"))),
        charm_buffs: names(part("charm").and_then(|charm| charm.get("buff"))),
        flask_life: of(flask, "life").unwrap_or(0.0),
        flask_mana: of(flask, "mana").unwrap_or(0.0),
        flask_charges: of(flask, "chargesMax").unwrap_or(0.0),
        flask_duration: of(flask, "duration").unwrap_or(0.0),
        hidden: is_set(&row, "hidden"),
        id: ids.get(&name).unwrap_or(&name).clone(),
        name,
        ..ItemBaseDef::default()
    }
}

fn gem((id, row): (String, Fields)) -> GemInfo {
    let shares = ["reqStr", "reqDex", "reqInt"].map(|name| number(&row, name).unwrap_or(0.0));
    GemInfo {
        id,
        name: plain_letters(&text(&row, "name").unwrap_or_default()),
        game_id: text(&row, "gameId").unwrap_or_default(),
        variant_id: text(&row, "variantId"),
        granted_effect_id: text(&row, "grantedEffectId").unwrap_or_default(),
        secondary_granted_effect_id: text(&row, "secondaryGrantedEffectId"),
        additional_granted_effect_id: text(&row, "additionalGrantedEffectId1"),
        further_granted_effect_ids: (2..=4).filter_map(|n| text(&row, &format!("additionalGrantedEffectId{n}"))).collect(),
        granted_effect_display_order: numbers(row.get("grantedEffectDisplayOrder")).into_iter().map(|at| at as usize).collect(),
        is_support: is_set(&row, "support"),
        is_vaal: is_set(&row, "vaalGem"),
        attributes: shares.map(|share| share > 0.0),
        attribute_shares: shares,
        natural_max_level: number(&row, "naturalMaxLevel").map(|level| level as u32),
        tags: set_names(row.get("tags")).into_iter().collect(),
    }
}

fn stat_pairs(value: Option<&Value>) -> Vec<(String, f64)> {
    items(value).filter_map(|pair| Some((pair[0].as_str()?.to_string(), pair[1].as_f64()?))).collect()
}

fn level(row: &Fields) -> SkillLevelDef {
    let cost = row.get("cost").and_then(Value::as_object);
    let cost_of = |name: &str| cost.and_then(|cost| number(cost, name));
    let own = |name: &str| number(row, name);
    SkillLevelDef {
        values: (1..).map_while(|n: u32| own(&n.to_string())).collect(),
        stat_interpolation: numbers(row.get("statInterpolation")).into_iter().map(|kind| kind as u8).collect(),
        level_requirement: own("levelRequirement").unwrap_or(0.0).max(0.0) as u32,
        actor_level: own("actorLevel").filter(|&level| level > 0.0),
        crit_chance: own("critChance"),
        damage_effectiveness: own("damageEffectiveness"),
        base_multiplier: own("baseMultiplier"),
        attack_speed_multiplier: own("attackSpeedMultiplier"),
        attack_time: own("attackTime"),
        additional_attack_time: own("additionalAttackTime"),
        cooldown: own("cooldown"),
        stored_uses: own("storedUses"),
        mana_reservation_percent: own("manaReservationPercent"),
        mana_reservation_flat: own("manaReservationFlat"),
        spirit_reservation_flat: own("spiritReservationFlat"),
        reservation_multiplier: own("reservationMultiplier"),
        life_reservation_percent: own("lifeReservationPercent"),
        life_reservation_flat: own("lifeReservationFlat"),
        mana_multiplier: own("manaMultiplier"),
        mana_cost: cost_of("Mana"),
        life_cost: cost_of("Life"),
        mana_cost_per_minute: cost_of("ManaPerMinute"),
        costs: crate::skills::COSTS.map(|name| cost_of(name).unwrap_or(0.0)),
        has_cost: cost.is_some(),
    }
}

fn levels(value: Option<&Value>) -> FxHashMap<u32, SkillLevelDef> {
    let listed = items(value).enumerate().map(|(at, row)| (at as u32 + 1, row));
    let keyed = value.and_then(Value::as_object).into_iter().flatten().filter_map(|(key, row)| Some((key.parse().ok()?, row)));
    listed.chain(keyed).filter_map(|(at, row)| Some((at, level(row.as_object()?)))).collect()
}

fn stat_set(row: &Fields) -> StatSetDef {
    StatSetDef {
        label: text(row, "label").unwrap_or_default(),
        base_effectiveness: number(row, "baseEffectiveness").unwrap_or(1.0),
        incremental_effectiveness: number(row, "incrementalEffectiveness").unwrap_or(0.0),
        damage_incremental_effectiveness: number(row, "damageIncrementalEffectiveness").unwrap_or(0.0),
        stats: names(row.get("stats")),
        constant_stats: stat_pairs(row.get("constantStats")),
        levels: levels(row.get("levels")),
        ..StatSetDef::default()
    }
}

fn skill(types: &FxHashMap<u32, &str>, (id, row): (String, Fields)) -> GrantedEffectDef {
    let type_name = |id: u32| types.get(&id).map_or_else(|| id.to_string(), |name| name.to_string());
    let in_order = |name: &str| numbers(row.get(name)).into_iter().map(|id| type_name(id as u32)).collect::<Vec<_>>();
    let any_order = |name: &str| {
        let mut ids: Vec<u32> = set_names(row.get(name)).iter().filter_map(|id| id.parse().ok()).collect();
        let listed = items(row.get(name)).enumerate().filter(|(_, on)| **on == Value::Bool(true)).map(|(at, _)| at as u32 + 1);
        ids.extend(listed);
        ids.sort_unstable();
        ids.into_iter().map(type_name).collect::<Vec<_>>()
    };
    let mut sets: Vec<StatSetDef> = items(row.get("statSets")).filter_map(Value::as_object).map(stat_set).collect();
    let (main, set_levels) = if sets.is_empty() {
        (StatSetDef { levels: FxHashMap::default(), ..stat_set(&row) }, FxHashMap::default())
    } else {
        let mut main = sets.remove(0);
        let set_levels = std::mem::take(&mut main.levels);
        (main, set_levels)
    };
    GrantedEffectDef {
        id,
        name: plain_letters(&text(&row, "name").unwrap_or_default()),
        support: is_set(&row, "support"),
        cast_time: number(&row, "castTime").unwrap_or(1.0),
        skill_types: any_order("skillTypes"),
        minion_skill_types: any_order("minionSkillTypes"),
        ignore_minion_types: is_set(&row, "ignoreMinionTypes"),
        is_trigger: is_set(&row, "isTrigger"),
        support_gems_only: is_set(&row, "supportGemsOnly"),
        add_skill_types: in_order("addSkillTypes"),
        require_skill_types: in_order("requireSkillTypes"),
        exclude_skill_types: in_order("excludeSkillTypes"),
        gem_families: names(row.get("gemFamily")),
        weapon_types: set_names(row.get("weaponTypes")),
        cannot_be_supported: is_set(&row, "cannotBeSupported"),
        color: number(&row, "color").unwrap_or(0.0) as u8,
        hidden: is_set(&row, "hidden"),
        from_item: is_set(&row, "fromItem"),
        from_tree: is_set(&row, "fromTree"),
        totem_id: number(&row, "skillTotemId").unwrap_or(0.0) as u32,
        base_effectiveness: main.base_effectiveness,
        incremental_effectiveness: main.incremental_effectiveness,
        damage_incremental_effectiveness: main.damage_incremental_effectiveness,
        stats: main.stats,
        constant_stats: main.constant_stats,
        quality_stats: stat_pairs(row.get("qualityStats")),
        extra_quality_stats: stat_pairs(row.get("altQualityStats")),
        levels: levels(row.get("levels")),
        stat_set_levels: set_levels,
        extra_stat_sets: sets,
        ..GrantedEffectDef::default()
    }
}

fn minion(game: Game, shield_per_life: f64, (id, row): (String, Fields)) -> MinionDef {
    let or = |name: &str, usual: f64| number(&row, name).unwrap_or(usual);
    let resists = |prefix: &str, [fire, cold, lightning, chaos]: [&str; 4]| [fire, cold, lightning, chaos].map(|kind| or(&format!("{prefix}{kind}Resist"), 0.0));
    MinionDef {
        name: text(&row, "name").unwrap_or_default(),
        life: or("life", 0.0),
        life_scaling: text(&row, "lifeScaling"),
        energy_shield: (or("energyShield", 0.0) * 10_000.0 / shield_per_life).round() / 100.0,
        armour: or("armour", 1.0),
        evasion: or("evasion", 1.0),
        resists: resists("", ["fire", "cold", "lightning", "chaos"]),
        companion_resists: resists("companion", ["Fire", "Cold", "Lightning", "Chaos"]),
        damage: or("damage", 1.0),
        damage_spread: or("damageSpread", 0.2),
        attack_time: or("attackTime", 1.0),
        crit_chance: or("critChance", 5.0),
        limit: text(&row, "limit"),
        weapon_type: text(&row, "weaponType1").map(|kind| if game == Game::Poe2 && kind == "Warstaff" { QUARTERSTAFF.to_string() } else { kind }),
        damage_ignores_attack_speed: is_set(&row, "baseDamageIgnoresAttackSpeed"),
        hostile: is_set(&row, "hostile"),
        companion_reservation: number(&row, "companionReservation"),
        spectre_reservation: number(&row, "spectreReservation"),
        skills: names(row.get("skillList")),
        id,
        ..MinionDef::default()
    }
}
