//! What the app asks about the engine and about the account that a build came from.

use redux_core::Result;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use super::{path, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("version", version), ("linked_character", linked_character)];

/// PoB saves the names of accounts and characters only in this form.
pub(crate) fn hidden_name(name: &str) -> String {
    Sha1::digest(name.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The older trees first. The plain tree of a league comes after its variants.
fn age(version: &str) -> (u32, u32, usize, &str) {
    let mut parts = version.splitn(3, '_');
    let mut number = || parts.next().and_then(|own| own.parse().ok()).unwrap_or(0);
    let (major, minor) = (number(), number());
    let variant = parts.next().unwrap_or("");
    let place = ["ruthless", "ruthless_alternate", "alternate"].iter().position(|own| *own == variant).unwrap_or(if variant.is_empty() { 4 } else { 3 });
    (major, minor, place, variant)
}

/// The host app adds its own folders. There is no PoB to name a version of.
fn version(read: &Read) -> Result<Value> {
    let mut versions: Vec<&str> = read.engine.tree_versions().collect();
    versions.sort_by_key(|own| age(own));
    Ok(json!({
        "game": if read.is_poe2() { "poe2" } else { "poe1" },
        "pobVersion": null,
        "pobBranch": null,
        "treeVersions": versions,
        "latestTreeVersion": read.engine.latest_tree_version(),
        "previewTreeVersions": [],
        "liveTargetVersion": if read.is_poe2() { "0_1" } else { "3_0" },
        "userPath": null,
        "buildPath": null,
    }))
}

fn linked_character(read: &Read) -> Result<Value> {
    let import = read.build.unread.get("").and_then(|own| own.xml.iter().find(|xml| xml.starts_with("<Import")));
    let saved = |name: &str| import.and_then(|xml| path::attribute(xml, name));
    let Some(hash) = saved("lastCharacterHash").filter(|own| !own.is_empty()) else {
        return Ok(json!({ "linked": false, "realm": null, "league": null, "name": null }));
    };
    let names = read.params["names"].as_array().into_iter().flatten().filter_map(Value::as_str);
    Ok(json!({
        "linked": true,
        "realm": saved("lastRealm").map(str::to_lowercase),
        "league": saved("lastLeague").map(path::plain),
        "name": names.into_iter().find(|name| hidden_name(name) == hash),
    }))
}
