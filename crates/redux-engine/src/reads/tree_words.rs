use std::path::Path;

use redux_core::Result;
use rustc_hash::FxHashMap;
use serde::Deserialize;
use serde_json::{json, Value};

/// The words and pictures of one tree version, which calculations do not need.
#[derive(Debug, Default)]
pub(crate) struct TreeWords {
    pub classes: Vec<ClassWords>,
    pub alternates: Vec<Alternate>,
    pub nodes: FxHashMap<u32, NodeWords>,
    pub overlays: serde_json::Map<String, Value>,
    pub orbits: Orbits,
    pub groups: FxHashMap<u32, (f64, f64)>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Orbits {
    pub skills_per_orbit: Vec<u32>,
    pub orbit_radii: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ClassWords {
    pub id: u32,
    pub name: String,
    pub attributes: [Option<f64>; 3],
    pub ascendancies: Vec<AscendancyWords>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AscendancyWords {
    pub id: Option<String>,
    pub name: String,
    pub internal_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NodeType {
    #[default]
    Normal,
    Notable,
    Keystone,
    Socket,
    Mastery,
    ClassStart,
    AscendClassStart,
    OnlyImage,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct NodeWords {
    pub skill: Option<u32>,
    pub name: String,
    pub icon: Option<String>,
    pub stats: Vec<String>,
    pub ascendancy_name: Option<String>,
    pub reminder_text: Option<Vec<String>>,
    pub flavour_text: Value,
    pub recipe: Vec<String>,
    pub node_overlay: Option<Value>,
    pub active_effect_image: Option<String>,
    pub active_icon: Option<String>,
    pub options: Value,
    pub mastery_effects: Vec<MasteryEffect>,
    pub unlock_constraint: Option<Value>,
    pub expansion_jewel: Option<Value>,
    pub proxy_key: Option<String>,
    pub class_start_index: Option<u32>,
    pub classes_start: Vec<String>,
    pub group: Option<u32>,
    pub is_notable: bool,
    pub is_keystone: bool,
    pub is_mastery: bool,
    pub is_jewel_socket: bool,
    pub is_ascendancy_start: bool,
    pub is_only_image: bool,
    pub is_multiple_choice: bool,
    pub is_multiple_choice_option: bool,
    pub is_multiple_choice_variant: bool,
    pub is_free_allocate: bool,
    pub is_switchable: bool,
    pub is_attribute: bool,
    pub is_blighted: bool,
    pub is_proxy: bool,
    pub is_campaign_reward: bool,
    pub contain_jewel_socket: bool,
    pub no_radius: bool,
    pub orbit: usize,
    pub orbit_index: u32,
    #[serde(skip)]
    pub kind: NodeType,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct MasteryEffect {
    pub effect: u32,
    pub stats: Vec<String>,
}

/// An ascendancy that a PoE1 character takes beside its own.
#[derive(Clone, Debug)]
pub(crate) struct Alternate {
    pub place: u32,
    /// What its passives name it.
    pub key: String,
    pub name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawTree {
    classes: Vec<RawClass>,
    alternate_ascendancies: Vec<AscendancyWords>,
    nodes: serde_json::Map<String, Value>,
    #[serde(rename = "nodeOverlay")]
    node_overlay: Option<serde_json::Map<String, Value>>,
    constants: Orbits,
    groups: Value,
}

fn overlays_of_poe1() -> serde_json::Map<String, Value> {
    let frames = [
        ("Normal", "PSSkillFrameActive", "PSSkillFrameHighlighted", "PSSkillFrame"),
        ("Notable", "NotableFrameAllocated", "NotableFrameCanAllocate", "NotableFrameUnallocated"),
        ("Keystone", "KeystoneFrameAllocated", "KeystoneFrameCanAllocate", "KeystoneFrameUnallocated"),
        ("Socket", "JewelFrameAllocated", "JewelFrameCanAllocate", "JewelFrameUnallocated"),
        ("Mastery", "AscendancyFrameLargeAllocated", "AscendancyFrameLargeCanAllocate", "AscendancyFrameLargeNormal"),
    ];
    frames.into_iter().map(|(kind, alloc, path, unalloc)| (kind.to_string(), json!({ "alloc": alloc, "path": path, "unalloc": unalloc }))).collect()
}

fn group_places(groups: Value) -> FxHashMap<u32, (f64, f64)> {
    let place = |own: &Value| Some((own.get("x")?.as_f64()?, own.get("y")?.as_f64()?));
    match groups {
        Value::Object(own) => own.iter().filter_map(|(id, group)| Some((id.parse().ok()?, place(group)?))).collect(),
        Value::Array(own) => own.iter().zip(1..).filter_map(|(group, id)| Some((id, place(group)?))).collect(),
        _ => FxHashMap::default(),
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawClass {
    name: String,
    #[serde(rename = "integerId")]
    integer_id: Option<u32>,
    base_str: Option<f64>,
    base_dex: Option<f64>,
    base_int: Option<f64>,
    ascendancies: Vec<AscendancyWords>,
}

// PoB leaves these PoE1 ascendancies out: no character can take them.
const RETIRED: [&str; 3] = ["Warden", "Warlock", "Primalist"];

impl TreeWords {
    pub fn read(path: &Path) -> Result<Self> {
        let raw: RawTree = serde_json::from_slice(&std::fs::read(path)?)?;
        let is_poe2 = raw.classes.iter().any(|class| class.name == "Monk");
        let classes = raw.classes.into_iter().zip(0..).map(|(class, place)| ClassWords {
            id: class.integer_id.or_else(|| redux_core::poe2_class_id(&class.name).filter(|_| is_poe2)).unwrap_or(place),
            name: class.name,
            attributes: [class.base_str, class.base_dex, class.base_int],
            ascendancies: class.ascendancies,
        });
        let alternates = raw.alternate_ascendancies.into_iter().zip(1..).filter(|(own, _)| !own.id.as_deref().is_some_and(|id| RETIRED.contains(&id)));
        let mut nodes = FxHashMap::default();
        for (key, value) in raw.nodes {
            if key == "root" {
                continue;
            }
            let mut node: NodeWords = serde_json::from_value(value)?;
            if node.ascendancy_name.as_deref().is_some_and(|own| RETIRED.contains(&own)) {
                continue;
            }
            node.kind = node.type_of();
            if let Some(id) = node.skill.or_else(|| key.parse().ok()) {
                nodes.insert(id, node);
            }
        }
        let mut classes: Vec<_> = classes.collect();
        classes.sort_by_key(|class| class.id);
        Ok(Self {
            classes,
            alternates: alternates.map(|(own, place)| Alternate { place, key: own.id.unwrap_or_else(|| own.name.clone()), name: own.name }).collect(),
            nodes,
            overlays: raw.node_overlay.unwrap_or_else(overlays_of_poe1),
            orbits: raw.constants,
            groups: group_places(raw.groups),
        })
    }

    pub fn class(&self, id: u32) -> Option<&ClassWords> {
        self.classes.iter().find(|class| class.id == id)
    }

    /// The classes that start at a passive.
    pub fn classes_at(&self, id: u32) -> impl Iterator<Item = &str> {
        let node = self.nodes.get(&id);
        let starts = move |class: &ClassWords| node.is_some_and(|node| node.class_start_index == Some(class.id) || node.classes_start.contains(&class.name));
        self.classes.iter().filter(move |class| starts(class)).map(|class| class.name.as_str())
    }

    pub fn is_alternate(&self, ascendancy: &str) -> bool {
        self.alternates.iter().any(|own| own.key == ascendancy)
    }
}

impl ClassWords {
    pub fn ascendancy(&self, id: u32) -> Option<&AscendancyWords> {
        self.ascendancies.get(id.checked_sub(1)? as usize)
    }
}

impl NodeWords {
    fn type_of(&self) -> NodeType {
        if self.class_start_index.is_some() || !self.classes_start.is_empty() {
            NodeType::ClassStart
        } else if self.is_ascendancy_start {
            NodeType::AscendClassStart
        } else if self.is_only_image {
            NodeType::OnlyImage
        } else if self.is_mastery {
            NodeType::Mastery
        } else if self.is_jewel_socket {
            NodeType::Socket
        } else if self.is_keystone {
            NodeType::Keystone
        } else if self.is_notable {
            NodeType::Notable
        } else {
            NodeType::Normal
        }
    }
}

impl NodeType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Notable => "Notable",
            Self::Keystone => "Keystone",
            Self::Socket => "Socket",
            Self::Mastery => "Mastery",
            Self::ClassStart => "ClassStart",
            Self::AscendClassStart => "AscendClassStart",
            Self::OnlyImage => "OnlyImage",
        }
    }
}
