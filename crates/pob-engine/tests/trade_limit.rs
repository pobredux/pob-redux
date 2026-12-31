use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

const TOO_COMPLEX: &str = r#"{"error":{"code":2,"message":"Query is too complex. Please reduce the amount of filters used.\nLogging in will increase this limit."}}"#;

fn query(weights: usize) -> Value {
    let filters: Vec<Value> = (0..weights).map(|i| json!({ "id": format!("explicit.stat_{i}"), "value": { "weight": weights - i } })).collect();
    json!({
        "query": {
            "status": { "option": "securable" },
            "stats": [
                { "type": "weight", "value": { "min": 10 }, "filters": filters },
                { "type": "and", "filters": [{ "id": "explicit.stat_99", "value": { "min": 1 } }] }
            ],
            "filters": {}
        },
        "sort": { "statgroup.0": "desc" }
    })
}

fn sent(state: &Value) -> (Value, Value) {
    let request = &state["requests"][0];
    assert_eq!(request["kind"], "search", "{state}");
    (request["id"].clone(), serde_json::from_str(request["body"].as_str().unwrap()).unwrap())
}

fn weight_ids(body: &Value) -> Vec<&str> {
    body["query"]["stats"][0]["filters"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect()
}

fn reply(engine: &Engine, id: &Value, status: u16, body: &str) -> Value {
    engine.call("trade_results_reply", &json!({ "id": id, "status": status, "body": body })).unwrap()
}

fn start(engine: &Engine, extra: Value) -> Value {
    let mut params = json!({ "slotName": "Boots", "league": "Test League", "statWeights": [{ "stat": "Life", "weightMult": 1 }] });
    params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    engine.call("trade_results_start", &params).unwrap()
}

/// Refuses every search over `limit` weighted stats, and returns the one that got through.
fn settle(engine: &Engine, mut state: Value, limit: usize) -> (Value, Vec<usize>, Value) {
    let mut sizes = vec![];
    loop {
        let (id, body) = sent(&state);
        sizes.push(weight_ids(&body).len());
        if weight_ids(&body).len() <= limit {
            return (id, sizes, body);
        }
        state = reply(engine, &id, 400, TOO_COMPLEX);
        assert_eq!(state["done"], false, "{state}");
    }
}

fn check(game: &str, resource: &str, site: &str) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(resource);
    if !root.join("SYNC.json").is_file() {
        eprintln!("skipping {game}: run pob-sync");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-trade-limit-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({ "name": "Trade limit test" })).unwrap();
    let full = query(33).to_string();

    let (id, sizes, body) = settle(&engine, start(&engine, json!({ "query": full })), 5);
    assert_eq!(sizes, [33, 16, 8, 4]);
    assert_eq!(weight_ids(&body), ["explicit.stat_0", "explicit.stat_1", "explicit.stat_2", "explicit.stat_3"]);
    assert_eq!(body["query"]["stats"][1], query(33)["query"]["stats"][1], "the required stat stays");

    assert_eq!(body["query"]["stats"][0]["value"], Value::Null, "the minimum was for all 33 stats");

    let ids: Vec<String> = (0..10).map(|i| format!("item{i}")).collect();
    let found = reply(&engine, &id, 200, &json!({ "id": "abc", "result": ids, "total": 10000 }).to_string());
    assert_eq!(found["trimmed"], json!({ "used": 4, "total": 33 }));
    assert_eq!(found["signInHelps"], true);
    assert_eq!(found["refusal"], Value::Null);
    assert_eq!(found["requests"][0]["kind"], "fetch", "{found}");

    let (id, sizes, _) = settle(&engine, start(&engine, json!({ "query": full })), 5);
    assert_eq!(sizes, [4], "the next slot starts at the size that worked");
    let empty = reply(&engine, &id, 200, &json!({ "id": "abc", "result": [], "total": 0 }).to_string());
    assert_eq!(empty["done"], true, "{empty}");
    assert_eq!(empty["requests"], json!([]));
    let (_, sizes, _) = settle(&engine, start(&engine, json!({ "query": full, "fullSize": true })), 3);
    assert_eq!(sizes, [33, 16, 8, 4, 3]);
    let (_, sizes, _) = settle(&engine, start(&engine, json!({ "query": full, "fullSize": true })), 40);
    assert_eq!(sizes, [33]);

    let mut state = start(&engine, json!({ "query": query(3).to_string(), "fullSize": true }));
    for _ in 0..2 {
        let (id, _) = sent(&state);
        state = reply(&engine, &id, 400, TOO_COMPLEX);
    }
    assert_eq!(state["done"], true, "{state}");
    assert_eq!(state["refusal"], "complex");
    assert_eq!(state["signInHelps"], true);

    let other = start(&engine, json!({ "query": full, "fullSize": true }));
    let failed = reply(&engine, &sent(&other).0, 400, r#"{"error":{"code":1,"message":"Unknown stat provided"}}"#);
    assert_eq!(failed["done"], true);
    assert_eq!(failed["refusal"], Value::Null);
    assert!(failed["error"].as_str().unwrap().contains("Unknown stat"));

    let boots = json!({ "raw": "Rarity: Rare\nWeak Stride\nRawhide Boots\nImplicits: 0\n+20 to maximum Life", "slot": "Boots" });
    let info = engine.call("buy_similar_info", &boots).unwrap();
    assert_eq!(info["compareSlot"], "Boots");
    let mut choices = boots.clone();
    choices.as_object_mut().unwrap().extend(json!({ "league": "Test League", "listed": 1 }).as_object().unwrap().clone());
    let url = engine.call("buy_similar_url", &choices).unwrap()["url"].clone();
    assert!(url.as_str().unwrap().starts_with(site), "{url}");
    let state = start(&engine, json!({ "url": url, "similar": true }));
    assert!(state["requests"][0]["url"].as_str().unwrap().ends_with("/Test%20League"), "{state}");
    let none = reply(&engine, &state["requests"][0]["id"], 200, &json!({ "id": "abc", "result": [], "total": 0 }).to_string());
    assert!(none["error"].as_str().unwrap().contains("No Matching Results"), "{none}");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn trade_limit_poe1() {
    check("poe1", "pob1", "https://www.pathofexile.com/trade/search/");
}

#[test]
fn trade_limit_poe2() {
    check("poe2", "pob", "https://pathofexile2.com/trade/search/poe2/");
}
