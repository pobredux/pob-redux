use redux_items::bench::{answer, Bench, Change};
use redux_items::data::{Game, ItemData};
use redux_items::item::Item;
use serde_json::{json, Value};

const VEST: &str = "Rarity: RARE\nBeast Pelt\nVile Robe\nItem Level: 80\nQuality: 20\nSockets: S S\nRune: None\nRune: None\nImplicits: 0\n+100 to maximum Life\n";
const RING: &str = "Rarity: RARE\nOblivion Coil\nTwo-Stone Ring\nItem Level: 80\nImplicits: 1\n+(12-16)% to Fire and Cold Resistances\n+60 to maximum Life\n";

fn ask(data: &ItemData, method: &str, params: Value) -> Result<Value, String> {
    answer(data, &Bench { level: 90.0, ..Default::default() }, method, &params).expect("an item command").map(|a| a.value)
}

#[test]
fn both_games_open_from_the_shipped_files() {
    for (game, base) in [(Game::Poe1, "Two-Stone Ring"), (Game::Poe2, "Vile Robe")] {
        let data = ItemData::shipped(game).unwrap();
        assert!(data.base_named(base).is_some());
        assert!(!data.uniques().is_empty());
    }
}

#[test]
fn text_survives_a_round_trip() {
    for (game, text) in [(Game::Poe1, RING), (Game::Poe2, VEST)] {
        let data = ItemData::shipped(game).unwrap();
        let once = Item::from_raw(&data, text).text(&data);
        assert_eq!(Item::from_raw(&data, &once).text(&data), once);
    }
}

#[test]
fn an_edit_of_a_draft_changes_only_its_text() {
    let data = ItemData::shipped(Game::Poe2).unwrap();
    let row = ask(&data, "item_customize", json!({ "raw": VEST, "operation": "props", "quality": 10 })).unwrap();
    assert!(row["raw"].as_str().unwrap().contains("Quality: 10"));
    let bench = Bench { items: [(3, Item::from_raw(&data, VEST))].into(), order: vec![3], ..Default::default() };
    let done = answer(&data, &bench, "set_item_props", &json!({ "itemId": 3, "quality": 5 })).unwrap().unwrap();
    match done.change {
        Change::Item(item) => assert_eq!(item.quality, Some(5.0)),
        _ => panic!("the edited item must come back"),
    }
    assert_eq!(bench.items[&3].quality, Some(20.0));
}

#[test]
fn a_tooltip_shows_the_item() {
    let data = ItemData::shipped(Game::Poe1).unwrap();
    let row = ask(&data, "item_tooltip", json!({ "raw": RING, "dbMode": false, "statDifferences": false })).unwrap();
    let lines: Vec<&str> = row["lines"].as_array().unwrap().iter().filter_map(|l| l["text"].as_str()).collect();
    assert_eq!(row["header"], "RARE");
    assert!(lines[0].ends_with("Oblivion Coil"));
    assert!(lines.iter().any(|l| l.ends_with("+60 to maximum Life")));
}

#[test]
fn bad_input_gives_an_error() {
    let data = ItemData::shipped(Game::Poe2).unwrap();
    for (method, params) in [
        ("item_customize", json!({ "raw": VEST, "operation": "nothing" })),
        ("item_customize", json!({ "raw": "", "operation": "props" })),
        ("item_raw", json!({ "itemId": 9 })),
        ("item_db_raw", json!({ "db": "unique", "name": "No such item" })),
        ("set_item_rune", json!({ "raw": VEST, "index": 900, "name": "None" })),
        ("item_tooltip", json!({ "raw": VEST })),
    ] {
        assert!(ask(&data, method, params.clone()).is_err(), "{method} {params}");
    }
}

#[test]
fn odd_values_never_stop_the_program() {
    let methods = "item_customize set_item_rune set_item_props set_item_base_choice sanctify_item set_item_variant set_item_shape set_item_enchant set_item_crucible set_item_anoint \
        corrupt_item list_slots get_items item_detail parse_item item_db_list item_db_raw item_raw item_prepare_preview craft_bases list_bases list_affixes item_regex_pool \
        item_affixes item_affix_rolls item_runes item_variants item_shape item_enchants item_crucible catalyst_info item_customization item_modifier_options item_anoints \
        item_corruptions item_edit equip_item_raw item_db_equip craft_item craft_rare item_tooltip body_runes";
    let operations = "affix props rune variant base shape crucible enchant anoint corruption sanctify normalize copy_anoints copy_augments rune_sockets vaal_modifier add_modifier modifier";
    let odd = [json!(null), json!(-1), json!(0), json!(1.5), json!(1e300), json!("\u{e9}%("), json!([]), json!([-1, "x", {}]), json!({ "a": 1 }), json!(true)];
    let keys = "index value pick modId modIds ranges rolls table range relativePosition seriesId section text source implicit quality itemLevel catalyst count sockets influences \
        clusterSkill clusterNodeCount selected line slot name db type baseName limit offset maxLevel query prefixes suffixes level variants nodeId sources";
    for (game, texts) in [(Game::Poe1, [RING, "Rarity: UNIQUE\nTabula Rasa\nSimple Robe\n"]), (Game::Poe2, [VEST, "Rarity: MAGIC\nRuby\n"])] {
        let data = ItemData::shipped(game).unwrap();
        for (at, method) in methods.split_whitespace().enumerate() {
            let operations: Vec<&str> = if method == "item_customize" { operations.split_whitespace().collect() } else { vec![""] };
            for operation in operations {
                for (turn, value) in odd.iter().enumerate() {
                    let mut params = json!({ "raw": texts[(at + turn) % 2], "text": texts[turn % 2], "operation": operation, "table": "prefixes", "section": "explicit", "index": 1 });
                    for (k, key) in keys.split_whitespace().enumerate() {
                        if (k + turn) % 3 != 0 {
                            params[key] = odd[(turn + k * (at + 1)) % odd.len()].clone();
                        }
                    }
                    params["operation"] = operation.into();
                    ask(&data, method, params.clone()).ok();
                    for key in keys.split_whitespace().skip(turn % 6).step_by(6) {
                        let mut params = json!({ "raw": texts[0], "text": texts[0], "operation": operation, "table": "suffixes", "section": "explicit", "index": 1, "statDifferences": false });
                        params[key] = value.clone();
                        ask(&data, method, params).ok();
                    }
                }
            }
        }
    }
}
