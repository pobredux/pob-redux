mod common;

use common::{call, session, xml};
use redux_core::Game;
use redux_engine::session::Session;
use serde_json::{json, Value};

fn rewards(session: &mut Session) -> Vec<Value> {
    call(session, "get_campaign_rewards", json!({}))["rewards"].as_array().unwrap().clone()
}

fn taken(session: &mut Session) -> (usize, usize) {
    let own = rewards(session);
    (own.iter().filter(|own| own["taken"] == true).count(), own.len())
}

fn relics(session: &mut Session) -> Value {
    rewards(session).into_iter().find(|own| own["name"] == "Clan Relics").unwrap()
}

fn spirit(session: &mut Session) -> f64 {
    call(session, "get_stats", json!({ "fields": ["Spirit"] }))["stats"]["Spirit"].as_f64().unwrap_or(0.0)
}

#[test]
fn a_default_set_of_rewards_starts_every_new_build_and_tree() {
    let Some(mut session) = session(Game::Poe2) else { return };
    let session = &mut session;
    assert_eq!(taken(session).0, 0);
    let bare = spirit(session);

    let all = call(session, "set_campaign_rewards", json!({ "taken": "all" }))["taken"].as_str().unwrap().to_string();
    let (count, total) = taken(session);
    assert_eq!(count, total);
    assert!(all.starts_with("all "));
    assert_eq!(spirit(session) - bare, 110.0);
    assert_eq!(call(session, "get_tree_state", json!({}))["pointsUsed"], 0);

    let own = relics(session);
    let second = own["options"][1]["effect"].clone();
    assert_ne!(own["effect"], second);
    let picked = all.replace(&format!("{}:{}", own["id"], own["effect"]), &format!("{}:{second}", own["id"]));
    call(session, "set_campaign_rewards", json!({ "taken": picked }));
    call(session, "set_app_options", json!({ "campaignRewards": picked }));

    let info = call(session, "new_build", json!({ "class": "Witch", "level": 1 }));
    assert_eq!(info["className"], "Witch");
    assert_eq!(taken(session), (total, total));
    assert_eq!(relics(session)["effect"], second);

    assert_eq!(call(session, "new_build", json!({}))["unsaved"], false);
    call(session, "select_class", json!({ "classId": 1, "ascendClassId": 1 }));
    assert_eq!(taken(session), (total, total));
    let saved = xml(session);

    call(session, "set_campaign_rewards", json!({ "taken": "" }));
    assert_eq!(taken(session).0, 0);
    call(session, "tree_undo", json!({}));
    assert_eq!(taken(session), (total, total));
    assert_eq!(relics(session)["effect"], second);
    call(session, "set_campaign_rewards", json!({ "taken": "" }));

    call(session, "create_spec", json!({}));
    assert_eq!(taken(session), (total, total));

    call(session, "set_app_options", json!({ "campaignRewards": "" }));
    call(session, "new_build", json!({}));
    assert_eq!(taken(session).0, 0);
    call(session, "load_build_xml", json!({ "xml": saved }));
    assert_eq!(taken(session), (total, total));
    assert_eq!(relics(session)["effect"], second);
}

#[test]
fn opening_a_build_never_adds_the_default_rewards() {
    let Some(mut session) = session(Game::Poe2) else { return };
    let saved = xml(&mut session);
    call(&mut session, "set_app_options", json!({ "campaignRewards": "all" }));
    call(&mut session, "load_build_xml", json!({ "xml": saved }));
    assert_eq!(taken(&mut session).0, 0);
}

#[test]
fn an_unknown_reward_changes_nothing() {
    let Some(mut session) = session(Game::Poe2) else { return };
    assert!(session.call("set_campaign_rewards", &json!({ "taken": "all 12:x" })).is_err());
    assert_eq!(taken(&mut session).0, 0);
}

#[test]
fn poe1_has_no_reward_nodes() {
    let Some(mut session) = session(Game::Poe1) else { return };
    call(&mut session, "set_app_options", json!({ "campaignRewards": "all" }));
    call(&mut session, "new_build", json!({}));
    assert_eq!(taken(&mut session), (0, 0));
    assert!(session.call("set_campaign_rewards", &json!({ "taken": "all" })).is_err());
}
