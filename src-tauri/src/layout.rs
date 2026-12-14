//! The custom layout's pages, one JSON file per game in the app config folder.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Window};

use crate::game::Game;

const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Serialize)]
struct Changed {
    game: &'static str,
    from: String,
}

fn path(app: &AppHandle, game: &str) -> Result<(Game, PathBuf), String> {
    let game = Game::from_id(game).ok_or_else(|| format!("unknown game {game}"))?;
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok((game, dir.join(format!("layout-{}.json", game.id()))))
}

#[tauri::command]
pub async fn layout_load(app: AppHandle, game: String) -> Result<Option<String>, String> {
    let (_, path) = path(&app, &game)?;
    tauri::async_runtime::spawn_blocking(move || match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Every window reloads the layout on `layout:changed`; the one that saved it skips its own event.
#[tauri::command]
pub async fn layout_save(app: AppHandle, window: Window, game: String, json: String) -> Result<(), String> {
    if json.len() > MAX_BYTES {
        return Err("layout is too large".into());
    }
    serde_json::from_str::<serde_json::Value>(&json).map_err(|e| e.to_string())?;
    let (game, path) = path(&app, &game)?;
    let from = window.label().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        if !crate::art::write_atomic(&path, json.as_bytes()) {
            return Err(format!("{}: could not write layout", path.display()));
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("layout:changed", Changed { game: game.id(), from });
    Ok(())
}
