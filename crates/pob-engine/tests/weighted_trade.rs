use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use reqwest::Url;
use serde_json::{Value, json};

const BOOTS: &str = "Rarity: Rare\nTrade Reference\nRawhide Boots\nImplicits: 0\n+55 to maximum Life\n20% increased Movement Speed";

// Use PoB's real calculator and generator with a small offline trade-stat cache.
const QUERY_MODS: &str = r##"return {
    Explicit = {
        life = {
            Boots = { min = 20, max = 60 },
            AbyssJewel = { min = 20, max = 60 },
            BaseJewel = { min = 20, max = 60 },
            specialCaseData = {},
            tradeMod = { id = "explicit.stat_3299347043", text = "+# to maximum Life" },
        },
        speed = {
            Boots = { min = 10, max = 30 },
            specialCaseData = {},
            tradeMod = { id = "explicit.stat_2250533757", text = "#% increased Movement Speed" },
        },
    },
    Implicit = {},
}"##;

fn snapshot(engine: &Engine) -> Value {
    json!({
        "items": engine.call("get_items", &Value::Null).unwrap(),
        "slots": engine.call("list_slots", &Value::Null).unwrap(),
        "weights": engine.call("trade_weights_get", &Value::Null).unwrap(),
        "undo": engine.eval("local t = launch.main.modes.BUILD.itemsTab; return { undo = #t.undo, redo = #t.redo }").unwrap(),
        "popups": engine.eval("return #launch.main.popups").unwrap(),
    })
}

fn unpack(engine: &Engine, state: &str) -> Value {
    let json = engine
        .eval(&format!(r#"return (Inflate(require("base64").decode((("{state}"):gsub("-", "+"):gsub("_", "/")))))"#))
        .unwrap();
    serde_json::from_str(json.as_str().unwrap()).unwrap()
}

fn parse_link(engine: &Engine, result: Value, expected_link: &str) -> Value {
    let url = Url::parse(result["tradeUrl"].as_str().unwrap()).unwrap();
    assert_eq!(url.query(), None);
    let (link, state) = url.as_str().rsplit_once('/').unwrap();
    assert_eq!(link, expected_link);
    unpack(engine, state)
}

fn check_listed_status(engine: &Engine, params: &Value, expected_link: &str) {
    let item = json!({ "raw": params["item_text"], "slot": params["slot"] });
    let info = engine.call("buy_similar_info", &item).unwrap();
    let statuses = info["listedStatus"].as_array().unwrap();
    assert_eq!(info["listed"].as_array().unwrap().len(), statuses.len());
    assert_eq!(info["listed"][0], "Instant Buyout");
    assert_eq!(info["listedStatus"], json!(["securable", "available", "online", "any"]));
    for status in statuses {
        let mut search = params.clone();
        search["status"] = status.clone();
        let query = parse_link(engine, engine.call("weighted_trade_link", &search).unwrap(), expected_link);
        assert_eq!(&query["status"]["option"], status);
    }
}

/// The link for one listing carries its seller, price, base and item level, and none of the weights that found it.
fn check_listing_link(engine: &Engine, game: &str, search: &Value) {
    let link = |search: &Value, currency: &str| {
        engine
            .eval(&format!(
                "local tq = launch.main.modes.BUILD.itemsTab.tradeQuery\nlocal entry = tq.resultTbl.Boots[1]\nentry.currency = {currency:?}\nentry.item_string = \"Rarity: Rare\\nWeak Stride\\nRawhide Boots\\nItem Level: 81\\nImplicits: 0\\n+10 to maximum Life\"\ntq.lastQueries.Boots = {:?}\nreturn true",
                search.to_string()
            ))
            .unwrap();
        let reply = engine.call("trade_result_query", &json!({ "key": "Boots", "index": 1 })).unwrap();
        unpack(engine, reply["state"].as_str().unwrap())
    };
    let query = link(search, "divine");
    assert!(query["stats"].as_array().unwrap().iter().all(|group| group["type"] != "weight"), "{query}");
    assert_eq!(query["status"], search["query"]["status"]);
    assert_eq!(query["type"], "Rawhide Boots");
    assert_eq!(query["filters"]["type_filters"]["filters"]["category"]["option"], "armour.boots");
    let group = if game == "poe2" { "type_filters" } else { "misc_filters" };
    assert_eq!(query["filters"][group]["disabled"], false);
    assert_eq!(query["filters"][group]["filters"]["ilvl"], json!({ "min": 81, "max": 81 }));
    assert_eq!(
        query["filters"]["trade_filters"],
        json!({ "disabled": false, "filters": { "account": { "input": "SellerAccount" }, "price": { "option": "divine", "min": 1, "max": 1 } } })
    );

    let unlisted = link(search, "not-a-currency");
    assert_eq!(unlisted["filters"]["trade_filters"]["filters"]["price"], search["query"]["filters"]["trade_filters"]["filters"]["price"]);

    let mut only_weights = search.clone();
    only_weights["query"]["stats"].as_array_mut().unwrap().truncate(1);
    assert_eq!(link(&only_weights, "divine")["stats"], json!([{ "type": "and", "filters": [] }]));
}

fn check_trade(game: &str, root_env: &str, resource: &str, expected_link: &str) {
    let root = std::env::var_os(root_env).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources")
            .join(resource)
    });
    if !root.join("SYNC.json").is_file() {
        eprintln!("skipping {game}: run pob-sync");
        return;
    }
    let user_dir =
        std::env::temp_dir().join(format!("pob-weighted-trade-{game}-{}", std::process::id()));
    let cache = user_dir.join("pob-redux-cache/Data");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("QueryMods.lua"), QUERY_MODS).unwrap();
    let engine = Engine::boot(EngineConfig {
        pob_root: root,
        user_dir,
        cache_dir: None,
        data_dir: None,
    })
    .unwrap();
    engine
        .call("new_build", &json!({ "name": "Weighted trade test" }))
        .unwrap();
    engine.call("set_level", &json!({ "level": 75 })).unwrap();
    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": "Boots", "text": "Rarity: Normal\nRawhide Boots"
            }),
        )
        .unwrap();
    let before = snapshot(&engine);

    let mut params = json!({
        "item_text": BOOTS,
        "slot": "Boots",
        "league": "Test League",
        "max_price": 2.5,
        "currency": "divine",
        "stat_weights": [{ "stat": "Life", "weightMult": 1 }]
    });
    engine
        .call(
            "trade_search_start",
            &json!({
                "slotName": "Boots", "statWeights": params["stat_weights"], "maxPrice": 10
            }),
        )
        .unwrap();
    let life = parse_link(
        &engine,
        engine.call("weighted_trade_link", &params).unwrap(),
        expected_link,
    );
    assert_eq!(
        life["filters"]["type_filters"]["filters"]["category"]["option"],
        "armour.boots"
    );
    assert_eq!(
        life["filters"]["trade_filters"]["filters"]["price"],
        json!({ "max": 2.5, "option": "divine" })
    );
    let weighted = &life["stats"][0];
    assert_eq!(weighted["type"], "weight");
    assert!(weighted["value"]["min"].as_f64().unwrap() > 0.0);
    assert!(weighted["filters"].as_array().unwrap().iter().any(|entry| {
        entry["id"] == "explicit.stat_3299347043"
            && entry["value"]["weight"].as_f64().unwrap() > 0.0
    }));
    assert_eq!(
        engine
            .call("trade_search_step", &json!({ "steps": 150 }))
            .unwrap()["done"],
        true
    );
    let manual = engine.call("trade_search_result", &Value::Null).unwrap();
    let state = manual["state"].as_str().unwrap().to_owned();
    let manual: Value = serde_json::from_str(manual["query"].as_str().unwrap()).unwrap();
    assert_eq!(manual["sort"]["statgroup.0"], "desc");
    assert_eq!(unpack(&engine, &state), manual["query"]);
    assert_eq!(
        manual["query"]["filters"]["trade_filters"]["filters"]["price"]["max"],
        10
    );

    params["stat_weights"][0]["stat"] = json!("EffectiveMovementSpeedMod");
    params["max_price"] = json!(30);
    params["currency"] = json!("equivalent");
    let speed = parse_link(
        &engine,
        engine.call("weighted_trade_link", &params).unwrap(),
        expected_link,
    );
    assert_ne!(weighted["filters"], speed["stats"][0]["filters"]);
    assert_eq!(
        speed["filters"]["trade_filters"]["filters"]["price"],
        json!({ "max": 30 })
    );

    check_listed_status(&engine, &params, expected_link);

    for (key, value) in [
        ("status", json!("bad-status")),
        ("slot", json!("Ring 1")),
        ("currency", json!("bad-currency")),
        ("item_text", json!("Rarity: Normal\nRawhide Boots")),
        (
            "stat_weights",
            json!([{ "stat": "NotAStat", "weightMult": 1 }]),
        ),
    ] {
        let mut invalid = params.clone();
        invalid[key] = value;
        assert!(
            engine.call("weighted_trade_link", &invalid).is_err(),
            "{key}"
        );
    }
    assert_eq!(snapshot(&engine), before);

    let stored = |args: Value| engine.call("trade_results_stored", &args).unwrap();
    assert_eq!(stored(json!({}))["rows"], json!([]));
    engine
        .eval(
            r#"local tq = launch.main.modes.BUILD.itemsTab.tradeQuery
local function listing(name, life, amount)
    return { amount = amount, currency = "divine", priceType = "~price", trader = "SellerAccount", whisper = "@Seller hi", weight = "0", id = name,
        item_string = "Rarity: Rare\n" .. name .. "\nRawhide Boots\nImplicits: 0\n+" .. life .. " to maximum Life" }
end
tq.slotTables.Boots = { slotName = "Boots" }
tq.resultTbl.Boots = { listing("Weak Stride", 10, 1), listing("Strong Stride", 90, 3) }
return true"#,
        )
        .unwrap();
    let all = stored(json!({}));
    let row = &all["rows"][0];
    assert_eq!(all["rows"].as_array().unwrap().len(), 1, "{all}");
    assert_eq!(row["key"], "Boots");
    assert_eq!(row["slot"], "Boots");
    assert_eq!(row["total"], 2);
    let names: Vec<&str> = row["results"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Strong Stride, Rawhide Boots", "Weak Stride, Rawhide Boots"], "{row}");
    for listing in row["results"].as_array().unwrap() {
        assert!(listing.get("trader").is_none() && listing.get("whisper").is_none(), "seller left in: {listing}");
        assert!(listing["raw"].as_str().unwrap().contains("Rawhide Boots"));
        assert_eq!(listing["currency"], "divine");
    }
    assert!(row["results"][0]["score"].as_f64().unwrap() > row["results"][1]["score"].as_f64().unwrap());
    check_listing_link(&engine, game, &manual);
    let one = stored(json!({ "limit": 1 }));
    assert_eq!(one["rows"][0]["results"].as_array().unwrap().len(), 1);
    assert_eq!(one["rows"][0]["total"], 2);
    assert_eq!(stored(json!({ "slot": "Helmet" }))["rows"], json!([]));
    assert_eq!(stored(json!({ "slot": "Boots" }))["rows"][0]["key"], "Boots");
    assert_eq!(stored(json!({ "sort": "Price" }))["rows"][0]["unpriced"], true, "no currency rates are loaded offline");
    assert!(engine.call("trade_results_stored", &json!({ "sort": "Cheapest" })).is_err());
    engine
        .eval(
            r#"local entries = launch.main.modes.BUILD.itemsTab.tradeQuery.resultTbl.Boots
for i, line in ipairs({ "+1 to Strength", "+40% to Fire Resistance" }) do
    entries[i].item_string = "Rarity: Rare\nTest Stride\nRawhide Boots\nImplicits: 0\n" .. line
    entries[i].evaluation = nil
end
return true"#,
        )
        .unwrap();
    let taken = engine
        .call("trade_results", &json!({ "key": "Boots", "sort": "StatValue", "statWeights": [{ "stat": "FireTakenHit", "weightMult": 1 }] }))
        .unwrap();
    let score = |i: usize| taken["results"][i]["score"].as_f64().unwrap();
    assert!(score(0) > score(1), "less fire damage taken sorts first: {taken}");
    assert_eq!(snapshot(&engine), before);

    if game == "poe1" {
        let sockets = engine
            .call(
                "search_tree",
                &json!({ "type": "Socket", "ascendancyName": false }),
            )
            .unwrap();
        let id = &sockets["nodes"][0]["id"];
        engine.call("alloc_node", &json!({ "id": id })).unwrap();
        let rows = engine.call("trade_rows", &Value::Null).unwrap();
        let slot = rows["sockets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|socket| &socket["nodeId"] == id)
            .expect("allocated jewel socket")["slot"]
            .clone();
        params["slot"] = slot;
        params["stat_weights"][0]["stat"] = json!("Life");
        for (base, category) in [
            ("Ghastly Eye Jewel", "jewel.abyss"),
            ("Cobalt Jewel", "jewel.base"),
        ] {
            params["item_text"] = json!(format!(
                "Rarity: Rare\nTrade Reference\n{base}\nImplicits: 0\n+35 to maximum Life"
            ));
            let search = parse_link(
                &engine,
                engine.call("weighted_trade_link", &params).unwrap(),
                expected_link,
            );
            assert_eq!(
                search["filters"]["type_filters"]["filters"]["category"]["option"],
                category
            );
        }
    }
}

#[test]
fn weighted_trade_poe1() {
    check_trade("poe1", "POB_REDUX_POB1_ROOT", "pob1", "https://www.pathofexile.com/trade/search/Test%20League");
}

#[test]
fn weighted_trade_poe2() {
    check_trade("poe2", "POB_REDUX_POB_ROOT", "pob", "https://pathofexile2.com/trade/search/poe2/Test%20League");
}

#[test]
fn special_trade_rows_poe1_socket_defaults() {
    let root = std::env::var_os("POB_REDUX_POB1_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob1"));
    if !root.join("SYNC.json").is_file() {
        eprintln!("skipping poe1: run pob-sync");
        return;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-special-rows-poe1-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).unwrap();
    engine.call("new_build", &json!({ "name": "Special rows test" })).unwrap();

    // Allocate two jewel sockets so Watcher's Eye sits in the second one, not sockets[0].
    let two_sockets: Value = engine
        .eval(
            r#"
            local b = launch.main.modes.BUILD
            local picked = {}
            for id, n in pairs(b.spec.nodes) do
                if n.type == "Socket" and not n.containJewelSocket then
                    b.spec.allocNodes[id] = n
                    picked[#picked + 1] = id
                    if #picked == 2 then break end
                end
            end
            b.spec:BuildAllDependsAndPaths()
            b.itemsTab:UpdateSockets()
            return picked
            "#,
        )
        .unwrap();
    assert_eq!(two_sockets.as_array().unwrap().len(), 2);

    let initial: Value = engine.call("trade_rows", &Value::Null).unwrap();
    let sockets = initial["sockets"].as_array().unwrap();
    assert!(sockets.len() >= 2);
    let second_slot = sockets[1]["slot"].as_str().unwrap();
    let second_node = sockets[1]["nodeId"].as_i64().unwrap();

    engine
        .call(
            "equip_item_raw",
            &json!({
                "slot": second_slot,
                "text": "Rarity: UNIQUE\nWatcher's Eye\nPrismatic Jewel\nImplicits: 0\n+5% to maximum Life"
            }),
        )
        .unwrap();

    let rows_resp: Value = engine.call("trade_rows", &Value::Null).unwrap();
    let rows = rows_resp["rows"].as_array().unwrap();
    let megalo = rows.iter().find(|r| r["special"] == "Megalomaniac").unwrap();
    let watchers = rows.iter().find(|r| r["special"] == "Watcher's Eye").unwrap();
    let pearl = rows.iter().find(|r| r["special"] == "Pearl of Tsoatha").unwrap();

    assert!(megalo["needs"].is_null());
    assert!(megalo["defaultNodeId"].is_null());
    assert_eq!(pearl["needs"], "ring");
    assert!(pearl["defaultNodeId"].is_null());
    assert_eq!(watchers["needs"], "socket");
    assert_eq!(watchers["defaultNodeId"], second_node);

    let _ = std::fs::remove_dir_all(user_dir);
}
