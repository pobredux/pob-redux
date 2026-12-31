use std::path::PathBuf;

use pob_engine::hybrid::Hybrid;
use pob_engine::{Engine, EngineConfig, EngineHandle, Error, Game};
use redux_engine::bridge::Handler;
use serde_json::{json, Value};

fn config(name: &str, game: Game) -> Option<EngineConfig> {
    let (var, dir) = if game == Game::Poe2 { ("POB_ROOT", "pob") } else { ("POB1_ROOT", "pob1") };
    let pob_root = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
    if !pob_root.join("Launch.lua").is_file() {
        eprintln!("skipping {}: no vendored PoB", game.id());
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-redux-panic-{name}-{}", game.id()));
    Some(EngineConfig { pob_root, user_dir, cache_dir: None, data_dir: None })
}

fn is_native(sidebar: &Value) -> bool {
    sidebar["rows"].as_array().unwrap().iter().any(|row| row["native"] == true)
}

#[test]
fn a_panic_gives_pobs_answer_and_the_next_call_is_native() {
    let while_locked = Handler::Asking(|engine, _, _| engine.with_base(|_| panic!("on purpose")));
    let on_a_calculation_thread = Handler::Asking(|engine, _, _| engine.with_calc_threads(|| panic!("on purpose")));
    for game in [Game::Poe2, Game::Poe1] {
        let Some(cfg) = config("handler", game) else { continue };
        let native = Hybrid::start(game, &cfg.pob_root);
        assert!(native.wait_ready());
        let pob = Engine::boot(cfg).unwrap();
        pob.call("new_build", &json!({ "name": "Panic", "level": 40 })).unwrap();
        let ask = |handler: Option<Handler>| match handler {
            Some(handler) => native.call_with(Some(handler), "get_sidebar", &Value::Null, |m, p| pob.call(m, p)).unwrap(),
            None if native.is_ready() => native.call_strict("get_sidebar", &Value::Null, |m, p| pob.call(m, p)).unwrap(),
            None => native.call("get_sidebar", &Value::Null, |m, p| pob.call(m, p)).unwrap(),
        };
        for handler in [while_locked, on_a_calculation_thread] {
            assert_eq!(ask(Some(handler))["rows"], pob.call("get_sidebar", &Value::Null).unwrap()["rows"]);
            assert!(is_native(&ask(None)), "{}", game.id());
        }
        ask(Some(while_locked));
        assert_eq!(native.state(), "failed");
        assert_eq!(ask(None)["rows"], pob.call("get_sidebar", &Value::Null).unwrap()["rows"]);
    }
}

#[test]
fn a_native_engine_that_cannot_start_leaves_pob_answering() {
    let Some(cfg) = config("start", Game::Poe2) else { return };
    let empty = std::env::temp_dir().join("pob-redux-panic-no-pob");
    std::fs::create_dir_all(empty.join("TreeData")).unwrap();
    let pob = Engine::boot(cfg).unwrap();
    pob.call("new_build", &json!({ "name": "Panic", "level": 40 })).unwrap();
    for native in [Hybrid::start_from(Game::Poe2, || panic!("on purpose")), Hybrid::start(Game::Poe2, &empty)] {
        assert!(!native.wait_ready());
        native.call("set_level", &json!({ "level": 50 }), |m, p| pob.call(m, p)).unwrap();
        let answer = native.call("get_sidebar", &Value::Null, |m, p| pob.call(m, p)).unwrap();
        assert_eq!(answer["rows"], pob.call("get_sidebar", &Value::Null).unwrap()["rows"]);
    }
}

#[test]
fn the_native_engine_turns_on_and_off_under_an_open_build() {
    for game in [Game::Poe2, Game::Poe1] {
        let Some(cfg) = config("switch", game) else { continue };
        let engine = EngineHandle::spawn_for_app(cfg, false);
        engine.wait_ready().unwrap();
        let call = |method: &str, params: Value| -> Result<Value, Error> { engine.call(method, params).map(|r| r.result) };
        let native_sidebar = || {
            let answer = engine.native()?.call_strict("get_sidebar", &Value::Null, |m, p| call(m, p.clone())).unwrap();
            Some(is_native(&answer))
        };
        call("new_build", json!({ "name": "Kept", "level": 33 })).unwrap();
        assert_eq!(native_sidebar(), None);
        for on in [true, false, true] {
            engine.set_native(on).unwrap();
            assert_eq!(engine.native().is_some_and(|native| native.wait_ready()), on);
            call("set_level", json!({ "level": 34 })).unwrap();
            assert_eq!(native_sidebar(), on.then_some(true), "{}", game.id());
            assert_eq!(call("get_build", Value::Null).unwrap()["level"], 34);
        }
    }
}
