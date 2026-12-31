use redux_core::{Game, NodeId};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AscendancyDef {
    pub id: String,
    pub name: String,
    pub internal_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ClassDef {
    pub index: u32,
    pub name: String,
    pub base_str: u32,
    pub base_dex: u32,
    pub base_int: u32,
    pub ascendancies: Vec<AscendancyDef>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CompactNode {
    pub id: NodeId,
    pub string_id: Option<String>,
    pub name: String,
    pub kind: u8,
    pub ascendancy: Option<String>,
    pub class_start_index: Option<u32>,
    pub stats: Vec<String>,
    pub neighbors: Vec<NodeId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ItemBaseDef {
    pub id: String,
    pub name: String,
    pub item_class: String,
    #[serde(default)]
    pub sub_type: Option<String>,
    pub req_level: u32,
    pub req_str: u32,
    pub req_dex: u32,
    pub req_int: u32,
    pub tags: Vec<String>,
    pub implicits: Vec<String>,
    pub armour: Option<(u32, u32)>,
    pub evasion: Option<(u32, u32)>,
    pub energy_shield: Option<(u32, u32)>,
    pub ward: Option<f64>,
    pub phys_min: Option<f64>,
    pub phys_max: Option<f64>,
    #[serde(default)]
    pub innate_damage: [[f64; 2]; 4],
    pub crit_chance: Option<f64>,
    pub attack_rate: Option<f64>,
    #[serde(default)]
    pub reload_time: Option<f64>,
    pub block: Option<u32>,
    pub movement_penalty: f64,
    pub spirit: Option<f64>,
    #[serde(default)]
    pub grants_without_reservation: bool,
    #[serde(default)]
    pub flask_buffs: Vec<String>,
    pub charm_buffs: Vec<String>,
    #[serde(default)]
    pub flask_life: f64,
    #[serde(default)]
    pub flask_mana: f64,
    #[serde(default)]
    pub flask_charges: f64,
    #[serde(default)]
    pub flask_duration: f64,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ModPoolEntry {
    pub id: String,
    pub group: String,
    pub generation_type: String,
    pub required_level: u32,
    pub stats: Vec<String>,
    pub spawn_weights: Vec<(String, u32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct GemDef {
    pub id: String,
    pub name: String,
    pub granted_effect_id: String,
    pub is_support: bool,
    pub tags: Vec<String>,
    pub req_str_pct: u32,
    pub req_dex_pct: u32,
    pub req_int_pct: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SkillDef {
    pub id: String,
    pub name: String,
    pub cast_time: f64,
    pub base_crit: f64,
    pub damage_effectiveness: f64,
    pub is_attack: bool,
    pub is_spell: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UniqueDef {
    pub name: String,
    pub base_name: String,
    pub variant: Option<String>,
    pub mod_lines: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BossDef {
    pub id: String,
    pub name: String,
    pub area: String,
    pub act: u32,
    pub level: u32,
    pub pinnacle: bool,
    pub armour: i32,
    pub evasion: i32,
    pub fire: i32,
    pub cold: i32,
    pub lightning: i32,
    pub chaos: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GameDataPack {
    pub game: Game,
    pub game_version: String,
    pub upstream_pin: Option<String>,
    pub tree_version: String,
    pub classes: Vec<ClassDef>,
    pub tree_nodes: Vec<CompactNode>,
    pub item_bases: Vec<ItemBaseDef>,
    pub mod_pool: Vec<ModPoolEntry>,
    pub gems: Vec<GemDef>,
    pub skills: Vec<SkillDef>,
    pub uniques: Vec<UniqueDef>,
    pub bosses: Vec<BossDef>,
    pub resistance_penalties: Vec<(u32, i32)>,
    pub mod_families: FxHashMap<String, Vec<String>>,
    pub rune_names: FxHashMap<String, String>,
}

impl GameDataPack {
    pub fn empty(game: Game) -> Self {
        Self {
            game,
            game_version: String::new(),
            upstream_pin: None,
            tree_version: String::new(),
            classes: Vec::new(),
            tree_nodes: Vec::new(),
            item_bases: Vec::new(),
            mod_pool: Vec::new(),
            gems: Vec::new(),
            skills: Vec::new(),
            uniques: Vec::new(),
            bosses: Vec::new(),
            resistance_penalties: Vec::new(),
            mod_families: FxHashMap::default(),
            rune_names: FxHashMap::default(),
        }
    }
}
