//! Community builds on api.pobredux.com; writes use a server session obtained with the user's GGG sign-in.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::CONTENT_TYPE;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use crate::ggg::GggState;
use crate::AppState;

const API: &str = "https://api.pobredux.com";
const UA: &str = concat!("pob-redux/", env!("CARGO_PKG_VERSION"));
/// The server ends a session after 24 hours; renewing an hour early keeps a write from being refused.
const SESSION_LIFETIME: u64 = 23 * 60 * 60;
const METHODS: [&str; 4] = ["GET", "POST", "PUT", "DELETE"];

#[derive(Serialize, Deserialize, Clone)]
struct Session {
    token: String,
    account: String,
    renew_at: u64,
}

#[derive(Default)]
struct Store {
    loaded: bool,
    session: Option<Session>,
}

#[derive(Default)]
pub struct CommunityState {
    store: tokio::sync::Mutex<Store>,
}

impl CommunityState {
    async fn store(&self, app: &AppHandle) -> tokio::sync::MutexGuard<'_, Store> {
        let mut store = self.store.lock().await;
        if !store.loaded {
            store.session = saved(app);
            store.loaded = true;
        }
        store
    }
}

/// POB_REDUX_COMMUNITY_API points a test build at another server, with its own saved session.
fn base() -> (String, &'static str) {
    match std::env::var("POB_REDUX_COMMUNITY_API") {
        Ok(url) if !url.trim().is_empty() => (url.trim().trim_end_matches('/').to_string(), "community-session-test"),
        _ => (API.to_string(), "community-session"),
    }
}

fn saved(app: &AppHandle) -> Option<Session> {
    serde_json::from_str(&crate::ai::stored_key(app, base().1)?).ok()
}

pub(crate) fn secrets(app: &AppHandle) -> Vec<String> {
    saved(app).map(|s| vec![s.token]).unwrap_or_default()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn error_code(&self) -> &str {
        self.body.pointer("/error/code").and_then(Value::as_str).unwrap_or_default()
    }

    fn error_message(&self) -> String {
        match self.body.pointer("/error/message").and_then(Value::as_str) {
            Some(message) => format!("api.pobredux.com: {message}"),
            None => format!("api.pobredux.com returned HTTP {}", self.status),
        }
    }
}

async fn send(client: &reqwest::Client, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<Reply, String> {
    let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
    let mut request = client.request(method, format!("{}{path}", base().0));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request.header(CONTENT_TYPE, "application/json").body(serde_json::to_vec(body).map_err(|e| e.to_string())?);
    }
    let resp = request.send().await.map_err(|e| format!("api.pobredux.com: {e}"))?;
    let status = resp.status().as_u16();
    let is_json = resp.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    let text = resp.text().await.map_err(|e| format!("api.pobredux.com: {e}"))?;
    let body = if is_json {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    } else if text.is_empty() {
        Value::Null
    } else {
        Value::String(text)
    };
    Ok(Reply { status, body })
}

async fn session_token(app: &AppHandle, state: &CommunityState, ggg: &GggState, fresh: bool) -> Result<String, String> {
    let mut store = state.store(app).await;
    if let Some(session) = store.session.as_ref().filter(|s| !fresh && s.renew_at > now()) {
        return Ok(session.token.clone());
    }
    let client = client()?;
    let mut ggg_token = crate::ggg::access_token(app, ggg, None).await?;
    for retried in [false, true] {
        let reply = send(&client, "POST", "/v1/auth/session", None, Some(&json!({ "ggg_token": ggg_token }))).await?;
        if reply.status == 401 && reply.error_code() == "ggg_rejected" && !retried {
            ggg_token = crate::ggg::access_token(app, ggg, Some(&ggg_token)).await?;
            continue;
        }
        let token = reply.body.get("token").and_then(Value::as_str).filter(|_| reply.status == 201);
        let Some(token) = token else {
            return Err(reply.error_message());
        };
        let account = reply.body.pointer("/account/name").and_then(Value::as_str).unwrap_or_default().to_string();
        let session = Session { token: token.to_string(), account, renew_at: now() + SESSION_LIFETIME };
        match serde_json::to_string(&session).map_err(|e| e.to_string()).and_then(|json| crate::ai::store_secret(app, base().1, &json)) {
            Ok(()) => {}
            Err(e) => log::warn!("community: the session will not outlive this run: {e}"),
        }
        store.session = Some(session);
        return Ok(token.to_string());
    }
    Err("pathofexile.com did not accept the sign-in. Sign in with Path of Exile again.".into())
}

fn allowed(method: &str, path: &str) -> bool {
    METHODS.contains(&method) && path.starts_with("/v1/") && !path.contains("..") && !path.contains('#') && !path.contains("//")
}

#[tauri::command]
pub async fn community_call(
    app: AppHandle,
    state: State<'_, CommunityState>,
    ggg: State<'_, GggState>,
    method: String,
    path: String,
    body: Option<Value>,
    auth: bool,
) -> Result<Reply, String> {
    if !allowed(&method, &path) {
        return Err(format!("{method} {path} is not an api.pobredux.com call"));
    }
    let client = client()?;
    if !auth {
        return send(&client, &method, &path, None, body.as_ref()).await;
    }
    let token = session_token(&app, &state, &ggg, false).await?;
    let reply = send(&client, &method, &path, Some(&token), body.as_ref()).await?;
    if reply.status != 401 {
        return Ok(reply);
    }
    let token = session_token(&app, &state, &ggg, true).await?;
    send(&client, &method, &path, Some(&token), body.as_ref()).await
}

/// Build Planner files for a PoB code, made on a spare engine so the open build and its undo history stay as they are.
#[tauri::command]
pub async fn community_game_build(state: State<'_, AppState>, code: String, name: String, author: Option<String>) -> Result<Value, String> {
    let engine = state.pool().spare();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let out = (|| {
            engine.wait_ready().map_err(|e| e.to_string())?;
            engine.call("load_build_code", json!({ "code": code, "name": name })).map_err(|e| e.to_string())?;
            engine.call("export_game_build", json!({ "mode": "current", "author": author })).map(|o| o.result).map_err(|e| e.to_string())
        })();
        engine.shutdown();
        crate::request_heap_reclaim();
        out
    })
    .await
    .map_err(|e| e.to_string())?;
    res
}

/// Ends the server session and forgets it, so a sign-out or another account never posts as the old one.
pub(crate) async fn forget(app: &AppHandle) {
    let state = app.state::<CommunityState>();
    let mut store = state.store(app).await;
    if let Some(session) = store.session.take() {
        if let Ok(client) = client() {
            if let Err(e) = send(&client, "DELETE", "/v1/auth/session", Some(&session.token), None).await {
                log::info!("community: could not end the server session: {e}");
            }
        }
    }
    if let Err(e) = crate::ai::clear_secret(app, base().1) {
        log::warn!("community: could not remove the saved session: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_api_paths_are_allowed() {
        assert!(allowed("GET", "/v1/builds?game=poe2&q=a%20b"));
        assert!(allowed("DELETE", "/v1/builds/AbCdEfGhIj/vote"));
        assert!(!allowed("PATCH", "/v1/builds"));
        assert!(!allowed("GET", "/healthz"));
        assert!(!allowed("GET", "/v1/../healthz"));
        assert!(!allowed("GET", "/v1//evil.example"));
        assert!(!allowed("GET", "https://evil.example/v1/"));
    }
}
