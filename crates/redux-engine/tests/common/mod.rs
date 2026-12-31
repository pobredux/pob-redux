use std::path::Path;

use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

/// `REDUX_DATA` names a folder that `reduxctl data-write` made. Without it the tests read PoB's files.
pub fn session(game: Game) -> Option<Session> {
    if let Some(root) = std::env::var_os("REDUX_DATA") {
        return Some(Session::new(ReduxEngine::boot_from_data_files(game, &Path::new(&root).join(game.id())).unwrap()).unwrap());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(if game == Game::Poe2 { "pob" } else { "pob1" });
    root.join("Launch.lua").is_file().then(|| Session::new(ReduxEngine::boot_from_pob_root(game, &root).unwrap()).unwrap())
}

pub fn call(session: &mut Session, method: &str, params: Value) -> Value {
    session.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

pub fn xml(session: &mut Session) -> Value {
    call(session, "save_build_xml", json!({}))["xml"].clone()
}
