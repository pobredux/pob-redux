//! Per-locale game translation packs: downloaded on demand from R2 into the
//! app's local data folder, verified by SHA-256 against the checked-in manifests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use tauri::{AppHandle, Manager, State};

use crate::downloads::{self, Job};
use crate::game::Game;
use crate::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocaleFile {
    hash: String,
    size: u64,
}

#[derive(Deserialize)]
struct LocaleManifest {
    files: BTreeMap<String, LocaleFile>,
}

fn manifest(game: Game) -> &'static LocaleManifest {
    static POE1: OnceLock<LocaleManifest> = OnceLock::new();
    static POE2: OnceLock<LocaleManifest> = OnceLock::new();
    match game {
        Game::Poe1 => POE1.get_or_init(|| serde_json::from_str(include_str!("../../locales/poe1.json")).expect("valid locales/poe1.json")),
        Game::Poe2 => POE2.get_or_init(|| serde_json::from_str(include_str!("../../locales/poe2.json")).expect("valid locales/poe2.json")),
    }
}

fn dev_file(game: Game, locale: &str) -> Option<PathBuf> {
    if !downloads::dev_files() {
        return None;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/locales")
        .join(game.id())
        .join(format!("{locale}.json.zst"));
    path.is_file().then_some(path)
}

fn cache_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok().map(|d| d.join("locales"))
}

fn decode_zst_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoded = zstd::stream::decode_all(&bytes[..]).map_err(|e| format!("{}: {e}", path.display()))?;
    String::from_utf8(decoded).map_err(|e| format!("{}: {e}", path.display()))
}

#[tauri::command]
pub async fn read_game_locale(app: AppHandle, state: State<'_, AppState>, locale: String) -> Result<Option<String>, String> {
    if locale.is_empty() || locale == "en" || !locale.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Ok(None);
    }
    let game = state.game();

    if let Some(dev_path) = dev_file(game, &locale) {
        return tauri::async_runtime::spawn_blocking(move || decode_zst_file(&dev_path).map(Some))
            .await
            .map_err(|e| e.to_string())?;
    }

    let Some(entry) = manifest(game).files.get(&locale) else {
        return Ok(None);
    };
    let Some(dir) = cache_dir(&app) else {
        return Err("no app local data directory".into());
    };
    let cached = dir.join(format!("{}.json.zst", entry.hash));
    if !downloads::present(&cached, entry.size) {
        let url = format!("{}/locales/{}.json.zst", downloads::base_url(), entry.hash);
        let job = Job { url, hash: entry.hash.clone(), size: entry.size, dest: cached.clone() };
        downloads::fetch_all(vec![job], Arc::new(|_| {})).await?;
    }

    tauri::async_runtime::spawn_blocking(move || decode_zst_file(&cached).map(Some))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_locale_manifests_have_valid_sha256_entries() {
        for game in [Game::Poe1, Game::Poe2] {
            let m = manifest(game);
            assert!(m.files.len() >= 10, "{} manifest has too few locales", game.id());
            for (loc, f) in &m.files {
                assert_eq!(f.hash.len(), 64, "{}:{} hash length", game.id(), loc);
                assert!(f.hash.bytes().all(|b| b.is_ascii_hexdigit()), "{}:{} hex hash", game.id(), loc);
                assert!(f.size > 0, "{}:{} size", game.id(), loc);
            }
        }
    }
}
