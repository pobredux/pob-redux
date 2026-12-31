use std::collections::BTreeSet;

use base64::engine::general_purpose::URL_SAFE;
use base64::Engine as _;
use redux_core::{share_code, NodeId, Result};
use serde_json::{json, Value};

use super::build_info::CLUSTER_NODES;
use super::tree_words::NodeType;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("code_game", code_game), ("build_file_code", build_file_code), ("export_tree_url", export_tree_url)];

const TREE_SITE: &str = "https://www.pathofexile.com/passive-skill-tree/";
const MOST_IN_URL: usize = 255;

fn holds_build_of(xml: &str, tag: &str) -> bool {
    xml.split(tag).skip(1).any(|rest| rest.starts_with(|next: char| next == '>' || next.is_whitespace()))
}

fn game_of(xml: &str) -> Option<&'static str> {
    [("<PathOfBuilding2", "poe2"), ("<PathOfBuilding", "poe1")].into_iter().find(|(tag, _)| holds_build_of(xml, tag)).map(|(_, game)| game)
}

fn code_game(read: &Read) -> Result<Value> {
    let code = read.param_text("code").filter(|code| !code.is_empty()).ok_or_else(|| wrong("params.code is required"))?;
    Ok(json!({ "game": game_of(&share_code::decode(code)?) }))
}

fn build_file_code(read: &Read) -> Result<Value> {
    let path = read.param_text("path").ok_or_else(|| wrong("params.path is required"))?;
    let xml = std::fs::read_to_string(path).map_err(|_| wrong(format!("could not read {path}")))?;
    if game_of(&xml) != Some(read.game().id()) {
        let game = if read.is_poe2() { "Path of Exile 2" } else { "Path of Exile 1" };
        return Err(wrong(format!("that file is not a {game} build")));
    }
    Ok(json!({ "code": share_code::encode(&xml)? }))
}

/// How many entries follow, then the entries.
fn push_counted(out: &mut Vec<u8>, entries: &[Vec<u8>]) {
    let entries = &entries[..entries.len().min(MOST_IN_URL)];
    out.push(entries.len() as u8);
    out.extend(entries.iter().flatten());
}

fn export_tree_url(read: &Read) -> Result<Value> {
    let spec = read.spec()?;
    let words = read.words_of(spec)?;
    let is_start = |id: &NodeId| words.nodes.get(id).is_some_and(|own| matches!(own.kind, NodeType::ClassStart | NodeType::AscendClassStart));
    let pair = |id: u32| (id as u16).to_be_bytes().to_vec();
    let ids: BTreeSet<NodeId> = read.shown_tree()?.taken.iter().copied().collect();
    let (clusters, passives): (Vec<NodeId>, Vec<NodeId>) = ids.into_iter().filter(|id| !is_start(id)).partition(|&id| id >= CLUSTER_NODES);
    let shown = &passives[..passives.len().min(MOST_IN_URL)];
    let masteries = shown.iter().filter_map(|id| Some([pair(*spec.mastery_effects.get(id)?), pair(*id)].concat()));
    let ascendancies = spec.secondary_ascend_class_id.unwrap_or(0) << 2 | spec.ascend_class_id;
    let mut bytes = vec![0, 0, 0, 6, spec.class_id as u8, ascendancies as u8];
    push_counted(&mut bytes, &shown.iter().map(|&id| pair(id)).collect::<Vec<_>>());
    push_counted(&mut bytes, &clusters.iter().map(|&id| pair(id - CLUSTER_NODES)).collect::<Vec<_>>());
    push_counted(&mut bytes, &masteries.collect::<Vec<_>>());
    Ok(json!({ "url": format!("{TREE_SITE}{}", URL_SAFE.encode(bytes)) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_game_of_a_build() {
        assert_eq!(game_of("<?xml?><PathOfBuilding2>"), Some("poe2"));
        assert_eq!(game_of("<PathOfBuilding\n>"), Some("poe1"));
        assert_eq!(game_of("<PathOfBuilding3>"), None);
    }
}
