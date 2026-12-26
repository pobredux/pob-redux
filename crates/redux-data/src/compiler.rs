use std::path::Path;

use redux_core::{Game, NodeKind, PassiveTree};
use rustc_hash::FxHashMap;
use serde::Deserialize;

use crate::schema::{AscendancyDef, BossDef, ClassDef, CompactNode, GameDataPack};
use crate::Result;

#[derive(Deserialize)]
struct RawTreeClasses {
    #[serde(default)]
    classes: Vec<RawClass>,
}

#[derive(Deserialize)]
struct RawClass {
    #[serde(default)]
    name: String,
    #[serde(default)]
    base_str: u32,
    #[serde(default)]
    base_dex: u32,
    #[serde(default)]
    base_int: u32,
    integer_id: Option<u32>,
    #[serde(default)]
    ascendancies: Vec<RawAscendancy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAscendancy {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    internal_id: Option<String>,
}

fn node_kind_code(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Normal => 0,
        NodeKind::Notable => 1,
        NodeKind::Keystone => 2,
        NodeKind::Socket => 3,
        NodeKind::Mastery => 4,
        NodeKind::ClassStart => 5,
        NodeKind::AscendancyStart => 6,
        NodeKind::OnlyImage => 7,
    }
}

pub fn compile_tree_into_pack(
    pack: &mut GameDataPack,
    tree_version: &str,
    tree_json_path: &Path,
) -> Result<()> {
    let text = std::fs::read_to_string(tree_json_path)?;
    let tree = PassiveTree::from_json_str(&text)?;
    let raw_classes: RawTreeClasses = serde_json::from_str(&text)?;

    pack.tree_version = tree_version.to_string();
    pack.classes = raw_classes
        .classes
        .into_iter()
        .enumerate()
        .map(|(i, c)| ClassDef {
            index: c.integer_id.unwrap_or(i as u32),
            name: c.name,
            base_str: c.base_str,
            base_dex: c.base_dex,
            base_int: c.base_int,
            ascendancies: c
                .ascendancies
                .into_iter()
                .map(|a| AscendancyDef {
                    id: a.id,
                    name: a.name,
                    internal_id: a.internal_id,
                })
                .collect(),
        })
        .collect();

    pack.tree_nodes = tree
        .nodes()
        .iter()
        .map(|n| CompactNode {
            id: n.id,
            string_id: n.string_id.clone(),
            name: n.name.clone(),
            kind: node_kind_code(n.kind),
            ascendancy: n.ascendancy.clone(),
            class_start_index: n.class_start_index,
            stats: n.stats.clone(),
            neighbors: n.neighbors.iter().map(|&idx| tree.node(idx).id).collect(),
        })
        .collect();
    Ok(())
}

pub fn import_mod_families_lua(lua_src: &str, game: Game) -> FxHashMap<String, Vec<String>> {
    let section_key = match game {
        Game::Poe1 => "poe1 = {",
        Game::Poe2 => "poe2 = {",
    };
    let mut out = FxHashMap::default();
    let Some(start) = lua_src.find(section_key) else {
        return out;
    };
    let rest = &lua_src[start + section_key.len()..];
    for line in rest.lines() {
        let trimmed = line.trim();
        if trimmed == "}," || trimmed == "}" {
            break;
        }
        if let Some(after_open) = trimmed.strip_prefix("[\"") {
            let Some((group, rhs)) = after_open.split_once("\"]") else {
                continue;
            };
            let Some((_, list_part)) = rhs.split_once('{') else {
                continue;
            };
            let Some((items, _)) = list_part.split_once('}') else {
                continue;
            };
            let fams: Vec<String> = items
                .split(',')
                .filter_map(|s| {
                    let t = s.trim();
                    t.strip_prefix('"')?.strip_suffix('"').map(str::to_string)
                })
                .collect();
            if !fams.is_empty() {
                out.insert(group.to_string(), fams);
            }
        }
    }
    out
}

pub fn import_rune_ids_lua(lua_src: &str) -> FxHashMap<String, String> {
    let mut out = FxHashMap::default();
    for line in lua_src.lines() {
        let trimmed = line.trim();
        if let Some(after_open) = trimmed.strip_prefix("[\"") {
            let Some((id, rhs)) = after_open.split_once("\"]") else {
                continue;
            };
            let Some((_, val_part)) = rhs.split_once('=') else {
                continue;
            };
            let val = val_part.trim().trim_end_matches(',').trim();
            if let Some(name) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                out.insert(id.to_string(), name.to_string());
            }
        }
    }
    out
}

pub fn import_bosses_lua(lua_src: &str) -> (Vec<(u32, i32)>, Vec<BossDef>) {
    let mut penalties = Vec::new();
    let mut bosses = Vec::new();
    for line in lua_src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("penalties = {") {
            let mut cur = rest;
            while let Some(o) = cur.find('{') {
                cur = &cur[o + 1..];
                let Some(c) = cur.find('}') else {
                    break;
                };
                if let Some((a, b)) = cur[..c].split_once(',') {
                    if let (Ok(lvl), Ok(pen)) = (a.trim().parse::<u32>(), b.trim().parse::<i32>()) {
                        penalties.push((lvl, pen));
                    }
                }
                cur = &cur[c + 1..];
            }
        } else if t.starts_with("{ id = \"") {
            let boss = BossDef {
                id: extract_lua_str(t, "id = \"").unwrap_or_default(),
                name: extract_lua_str(t, "name = \"").unwrap_or_default(),
                area: extract_lua_str(t, "area = \"").unwrap_or_default(),
                act: extract_lua_int(t, "act = ").unwrap_or(0) as u32,
                level: extract_lua_int(t, "level = ").unwrap_or(0) as u32,
                pinnacle: t.contains("pinnacle = true"),
                armour: extract_lua_int(t, "armour = ").unwrap_or(0),
                evasion: extract_lua_int(t, "evasion = ").unwrap_or(0),
                fire: extract_lua_int(t, "fire = ").unwrap_or(0),
                cold: extract_lua_int(t, "cold = ").unwrap_or(0),
                lightning: extract_lua_int(t, "lightning = ").unwrap_or(0),
                chaos: extract_lua_int(t, "chaos = ").unwrap_or(0),
            };
            if !boss.id.is_empty() {
                bosses.push(boss);
            }
        }
    }
    (penalties, bosses)
}

fn extract_lua_str(line: &str, prefix: &str) -> Option<String> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_lua_int(line: &str, prefix: &str) -> Option<i32> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    token.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{read_pack_bytes, write_pack_bytes};

    #[test]
    fn compiles_and_round_trips_both_game_packs_from_workspace() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mod_fam_src =
            std::fs::read_to_string(root.join("crates/pob-engine/lua/mod_families.lua")).unwrap();
        let bosses_src =
            std::fs::read_to_string(root.join("crates/pob-engine/lua/bosses.lua")).unwrap();
        let runes_src =
            std::fs::read_to_string(root.join("crates/pob-engine/lua/rune_ids.lua")).unwrap();

        let poe2_tree = root.join("trees/poe2/1_0/tree.json");
        if poe2_tree.is_file() {
            let mut pack = GameDataPack::empty(Game::Poe2);
            compile_tree_into_pack(&mut pack, "1_0", &poe2_tree).unwrap();
            pack.mod_families = import_mod_families_lua(&mod_fam_src, Game::Poe2);
            let (pens, bosses) = import_bosses_lua(&bosses_src);
            pack.resistance_penalties = pens;
            pack.bosses = bosses;
            pack.rune_names = import_rune_ids_lua(&runes_src);

            assert!(pack.tree_nodes.len() > 5000);
            assert!(pack.classes.len() >= 6);
            assert!(pack.mod_families.len() > 100);
            assert!(pack.bosses.len() > 50);
            assert!(pack.rune_names.len() > 100);

            let bytes = write_pack_bytes(&pack).unwrap();
            let decoded = read_pack_bytes(&bytes).unwrap();
            assert_eq!(decoded.tree_nodes.len(), pack.tree_nodes.len());
            assert_eq!(decoded.bosses.len(), pack.bosses.len());
            assert_eq!(decoded.game, Game::Poe2);
        }

        let poe1_tree = root.join("src-tauri/resources/pob1/TreeData/3_30/tree.json");
        if poe1_tree.is_file() {
            let mut pack = GameDataPack::empty(Game::Poe1);
            compile_tree_into_pack(&mut pack, "3_30", &poe1_tree).unwrap();
            pack.mod_families = import_mod_families_lua(&mod_fam_src, Game::Poe1);

            assert!(pack.tree_nodes.len() > 3000);
            assert_eq!(pack.classes.len(), 7);
            assert!(pack.mod_families.len() > 100);

            let bytes = write_pack_bytes(&pack).unwrap();
            let decoded = read_pack_bytes(&bytes).unwrap();
            assert_eq!(decoded.tree_nodes.len(), pack.tree_nodes.len());
            assert_eq!(decoded.game, Game::Poe1);
        }
    }
}
