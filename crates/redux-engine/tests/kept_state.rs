mod common;

use common::{call, session, xml};
use redux_core::Game;
use redux_engine::session::Session;
use serde_json::{json, Value};

const GAMES: [Game; 2] = [Game::Poe2, Game::Poe1];

fn is_taken(session: &Session, id: u32) -> bool {
    session.build().specs[session.build().active_spec - 1].allocated.contains(&id)
}

/// A free passive that costs one point.
fn one_step(session: &Session) -> u32 {
    let build = session.build();
    let tree = session.engine().tree_for_build(build);
    let routes = session.engine().routes(build).unwrap();
    let small = |id: &u32| tree.node_by_id(*id).is_some_and(|node| node.kind == redux_core::NodeKind::Normal && node.ascendancy.is_none() && !node.is_free_allocate);
    let mut ids: Vec<u32> = tree.nodes().iter().map(|node| node.id).filter(|id| routes.cost(*id) == Some(1)).filter(small).collect();
    ids.sort_unstable();
    ids[0]
}

#[test]
fn a_picked_boss_survives_a_save() {
    let Some(mut session) = session(Game::Poe2) else { return };
    let bosses = call(&mut session, "list_bosses", json!({}))["bosses"].as_array().unwrap().clone();
    assert!(!bosses.is_empty());
    let same = |a: &Value, b: &Value| ["level", "armour", "evasion", "fire", "cold", "lightning", "chaos"].iter().all(|key| a[key] == b[key]);
    for boss in &bosses {
        let set = call(&mut session, "set_enemy", json!({ "monster": boss["id"] }));
        let saved = xml(&mut session);
        call(&mut session, "load_build_xml", json!({ "xml": saved }));
        let kept = call(&mut session, "get_sidebar", json!({}))["enemy"]["monster"].clone();
        let twin = bosses.iter().find(|own| own["id"] == kept["id"]);
        assert!(kept["id"] == set["monster"]["id"] && twin.is_some_and(|twin| same(twin, boss)), "{}: {kept}", boss["name"]);
    }
    call(&mut session, "set_enemy", json!({ "boss": "None" }));
    assert!(call(&mut session, "get_sidebar", json!({}))["enemy"]["monster"].is_null());
    call(&mut session, "new_build", json!({}));
    assert!(call(&mut session, "get_sidebar", json!({}))["enemy"]["monster"].is_null());
}

#[test]
fn ignored_findings_and_overview_stats_stay_with_their_build() {
    for game in GAMES {
        let Some(mut session) = session(game) else { continue };
        let kept = |session: &mut Session| {
            let saved = xml(session).to_string();
            (saved.contains("res.elemental"), saved.contains("<OverviewStats"))
        };
        call(&mut session, "ignore_finding", json!({ "id": "res.elemental", "severity": "high" }));
        call(&mut session, "set_overview_stats", json!({ "columns": { "offence": ["AverageDamage"] } }));
        let saved = xml(&mut session);
        assert_eq!(kept(&mut session), (true, true));
        call(&mut session, "new_build", json!({}));
        call(&mut session, "get_overview_stats", json!({}));
        assert_eq!(kept(&mut session), (false, false));
        call(&mut session, "load_build_xml", json!({ "xml": saved }));
        call(&mut session, "sanity_check", json!({}));
        assert_eq!(kept(&mut session), (true, true));
        assert_eq!(call(&mut session, "get_overview_stats", json!({}))["columns"]["offence"], json!(["AverageDamage"]));
        call(&mut session, "set_overview_stats", json!({ "columns": { "offence": "default" } }));
        assert_eq!(kept(&mut session), (true, false));
    }
}

#[test]
fn a_tree_link_gives_every_passive_its_path() {
    for game in GAMES {
        let Some(mut session) = session(game) else { continue };
        for _ in 0..12 {
            let next = one_step(&session);
            call(&mut session, "alloc_node", json!({ "id": next }));
        }
        let state = |session: &mut Session| call(session, "get_tree_state", json!({}))["allocatedNodes"].clone();
        let taken = state(&mut session);
        let url = call(&mut session, "export_tree_url", json!({}))["url"].clone();
        call(&mut session, "reset_tree", json!({}));
        assert_ne!(state(&mut session), taken);
        call(&mut session, "import_tree_url", json!({ "url": url }));
        assert_eq!(state(&mut session), taken);
        let next = one_step(&session);
        call(&mut session, "alloc_node", json!({ "id": next }));
        assert!(is_taken(&session, next));
    }
}

#[test]
fn the_first_edit_on_a_copied_or_new_tree_can_be_undone() {
    for game in GAMES {
        let Some(mut session) = session(game) else { continue };
        for add in ["copy_spec", "create_spec"] {
            call(&mut session, add, json!({}));
            let id = one_step(&session);
            call(&mut session, "alloc_node", json!({ "id": id }));
            assert!(is_taken(&session, id), "{add}");
            call(&mut session, "tree_undo", json!({}));
            assert!(!is_taken(&session, id), "{add}");
        }
    }
}

#[test]
fn a_two_handed_weapon_takes_the_off_hand_out() {
    for (game, club) in [(Game::Poe2, "Wooden Club"), (Game::Poe1, "Driftwood Club")] {
        let Some(mut session) = session(game) else { continue };
        let equip = |session: &mut Session, slot: &str, base: &str| call(session, "equip_item_raw", json!({ "slot": slot, "text": format!("Rarity: NORMAL\n{base}") }))["itemId"].clone();
        let worn = |session: &Session| json!(session.build().active_item_set_ref().unwrap().slots.get("Weapon 2").copied().unwrap_or(0));
        equip(&mut session, "Weapon 1", club);
        let shield = equip(&mut session, "Weapon 2", "Splintered Tower Shield");
        assert_eq!(worn(&session), shield);
        let bow = equip(&mut session, "Weapon 1", "Crude Bow");
        assert_eq!(worn(&session), json!(0));
        call(&mut session, "unequip_item", json!({ "slot": "Weapon 1" }));
        call(&mut session, "equip_item", json!({ "slot": "Weapon 2", "itemId": shield }));
        assert_eq!(worn(&session), shield);
        call(&mut session, "equip_item", json!({ "slot": "Weapon 1", "itemId": bow }));
        assert_eq!(worn(&session), json!(0));
    }
}

#[test]
fn auto_save_leaves_a_file_that_something_else_changed() {
    let Some(mut session) = session(Game::Poe2) else { return };
    let file = std::env::temp_dir().join(format!("redux-auto-save-{}.xml", std::process::id()));
    call(&mut session, "set_level", json!({ "level": 20 }));
    call(&mut session, "save_build_file", json!({ "path": file }));
    let old = std::fs::read_to_string(&file).unwrap();
    let auto = |session: &mut Session, level: u32| {
        let generation = call(session, "set_level", json!({ "level": level }))["generation"].clone();
        let generation = if generation.is_null() { call(session, "get_build", json!({}))["generation"].clone() } else { generation };
        call(session, "save_build_file", json!({ "auto": true, "generation": generation }))
    };
    assert_eq!(auto(&mut session, 30)["ok"], true);
    let mine = call(&mut session, "save_build_xml", json!({}));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::write(&file, old).unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
    assert_eq!(auto(&mut session, 40), json!({ "skipped": "changed" }));

    let snapshot = |unsaved: bool| json!({ "xml": mine["xml"], "path": file, "fileModified": mine["fileModified"], "unsaved": unsaved });
    assert_eq!(call(&mut session, "load_build_xml", snapshot(false))["level"], 20);
    let kept = call(&mut session, "load_build_xml", snapshot(true));
    assert_eq!((&kept["level"], &kept["unsaved"]), (&json!(30), &json!(true)));
    assert_eq!(auto(&mut session, 41), json!({ "skipped": "changed" }));
    std::fs::remove_file(&file).unwrap();
}
