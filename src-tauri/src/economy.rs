//! PoE1 poe.ninja prices, read from the pobredux-economy Worker's copy because poe.ninja asks apps to use their own server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::StatusCode;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

const BASE: &str = "https://economy.pobredux.com/poe1";
const FRESH: Duration = Duration::from_secs(10 * 60);

struct Cached {
    at: Instant,
    etag: Option<String>,
    body: Value,
}

static CACHE: LazyLock<Mutex<HashMap<String, Cached>>> = LazyLock::new(Default::default);

fn safe_file(file: &str) -> bool {
    file.strip_suffix(".json")
        .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

fn disk_path(app: &AppHandle, file: &str) -> Option<PathBuf> {
    app.path().app_cache_dir().ok().map(|d| d.join("economy").join("poe1").join(file))
}

fn remember(file: &str, etag: Option<String>, body: Value) -> Value {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.insert(file.to_string(), Cached { at: Instant::now(), etag, body: body.clone() });
    body
}

async fn fetch(app: &AppHandle, file: &str) -> Result<Value, String> {
    if !safe_file(file) {
        return Err(format!("not a price file: {file}"));
    }
    let (etag, stale) = {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        match cache.get(file) {
            Some(c) if c.at.elapsed() < FRESH => return Ok(c.body.clone()),
            Some(c) => (c.etag.clone(), Some(c.body.clone())),
            None => (None, None),
        }
    };
    let disk = disk_path(app, file);
    let stale = stale.or_else(|| disk.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()));

    let client = reqwest::Client::builder()
        .user_agent(concat!("pob-redux/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(format!("{BASE}/{file}"));
    if let (Some(tag), Some(_)) = (&etag, &stale) {
        req = req.header(IF_NONE_MATCH, tag);
    }
    let failed = |why: String| stale.clone().map(|body| remember(file, etag.clone(), body)).ok_or(why);
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => return failed(format!("economy.pobredux.com: {e}")),
    };
    if resp.status() == StatusCode::NOT_MODIFIED {
        return failed("economy.pobredux.com returned 304 with nothing cached".into());
    }
    if !resp.status().is_success() {
        return failed(format!("economy.pobredux.com returned HTTP {}", resp.status()));
    }
    let tag = resp.headers().get(ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return failed(format!("economy.pobredux.com: {e}")),
    };
    let body: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return failed(format!("economy.pobredux.com sent bad JSON: {e}")),
    };
    if let Some(path) = disk {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, &bytes);
    }
    Ok(remember(file, tag, body))
}

/// The leagues with prices, and the prices for `league` (the first league when it is missing or unknown) or why they failed.
#[tauri::command]
pub async fn economy_prices(app: AppHandle, league: Option<String>) -> Result<Value, String> {
    let index = fetch(&app, "leagues.json").await?;
    let leagues: Vec<&Value> = index["leagues"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let pick = league.as_deref().and_then(|id| leagues.iter().find(|l| l["id"].as_str() == Some(id))).or(leagues.first());
    let Some(file) = pick.and_then(|l| l["file"].as_str()) else {
        return Err("economy.pobredux.com lists no leagues".into());
    };
    let list: Vec<Value> = leagues.iter().map(|l| json!({ "id": l["id"], "name": l["name"] })).collect();
    Ok(match fetch(&app, file).await {
        Ok(prices) => json!({ "leagues": list, "prices": prices, "error": null }),
        Err(e) => json!({ "leagues": list, "prices": null, "error": e }),
    })
}

#[cfg(test)]
mod tests {
    use super::safe_file;

    #[test]
    fn only_plain_price_files() {
        assert!(safe_file("leagues.json"));
        assert!(safe_file("hardcore-covens.json"));
        assert!(!safe_file("../settings.json"));
        assert!(!safe_file("a/b.json"));
        assert!(!safe_file(".json"));
        assert!(!safe_file("covens.txt"));
    }
}
