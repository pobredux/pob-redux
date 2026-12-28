//! Providers, keys, and the request proxy for the in-app chat panel.
//!
//! Claude and Codex run through the user's own CLI (`agent`). Ollama and any
//! OpenAI-compatible server are the HTTP providers: the webview asks for a
//! stream by provider id and path, and this module makes the request from Rust
//! and pushes the response back in chunks.
//!
//! The credential store here holds the decision backends' keys, the HTTP
//! providers' optional keys and the pathofexile.com sign-in. They live in the
//! OS credential store and are never sent to the webview. On Windows, a key
//! that Credential Manager refuses goes to a DPAPI-encrypted file instead
//! (`key_file`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::agent::{self, AgentStatus, Cli, CLIS};

const SERVICE: &str = "dev.pobredux.desktop";

#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ApiKind {
    /// The user's own CLI runs the conversation.
    Agent,
    /// `/chat/completions` and `/models`, run by the panel's own loop.
    OpenAiCompatible,
}

pub struct Provider {
    pub id: &'static str,
    pub label: &'static str,
    /// None: the user has to give the address.
    pub default_base: Option<&'static str>,
    pub needs_key: bool,
    pub keys_url: Option<&'static str>,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "ollama-local",
        label: "Ollama (Local)",
        default_base: Some("http://localhost:11434/v1"),
        needs_key: false,
        keys_url: None,
    },
    Provider {
        id: "llamacpp-local",
        label: "llama.cpp (Local)",
        default_base: Some("http://localhost:8080/v1"),
        needs_key: false,
        keys_url: None,
    },
    Provider {
        id: "openrouter",
        label: "OpenRouter",
        default_base: Some("https://openrouter.ai/api/v1"),
        needs_key: true,
        keys_url: Some("https://openrouter.ai/keys"),
    },
    Provider {
        id: "openai-compatible",
        label: "OpenAI-compatible",
        default_base: None,
        needs_key: false,
        keys_url: None,
    },
];

fn find(id: &str) -> Result<&'static Provider, String> {
    PROVIDERS.iter().find(|p| p.id == id).ok_or_else(|| format!("unknown provider {id}"))
}

/// Base URLs the user set. Stored app-side (not secret); keys are kept apart
/// from it.
#[derive(Default)]
pub struct AiState {
    bases: Mutex<HashMap<String, String>>,
}

impl AiState {
    pub fn new(app: &AppHandle) -> Self {
        Self { bases: Mutex::new(read_bases(app).unwrap_or_default()) }
    }
}

fn bases_path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("providers.json"))
}

fn read_bases(app: &AppHandle) -> Option<HashMap<String, String>> {
    serde_json::from_str(&std::fs::read_to_string(bases_path(app)?).ok()?).ok()
}

fn write_bases(app: &AppHandle, bases: &HashMap<String, String>) -> Result<(), String> {
    let path = bases_path(app).ok_or("no config dir")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(bases).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn base_url(app: &AppHandle, p: &Provider) -> Option<String> {
    app.state::<AiState>()
        .bases
        .lock()
        .unwrap()
        .get(p.id)
        .cloned()
        .or_else(|| p.default_base.map(String::from))
}

fn require_base(app: &AppHandle, p: &Provider) -> Result<String, String> {
    let base = base_url(app, p).ok_or_else(|| format!("{} has no address yet. Set it in Settings > Assistant.", p.label))?;
    check_address(&base)?;
    Ok(base)
}

/// Keys and builds may only cross the internet encrypted, so plain http is for this computer and the local network.
pub(crate) fn check_address(address: &str) -> Result<(), String> {
    let url = tauri::Url::parse(address).map_err(|_| "The address must start with http:// or https://.".to_string())?;
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_local(&url) => Ok(()),
        "http" => Err("Use https:// for this address. http:// only works for this computer and your local network.".into()),
        _ => Err("The address must start with http:// or https://.".into()),
    }
}

fn is_local(url: &tauri::Url) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    let v4 = |ip: Ipv4Addr| {
        let [a, b, ..] = ip.octets();
        // 100.64.0.0/10 is what Tailscale and similar private networks hand out.
        ip.is_loopback() || ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
    };
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => v4(ip),
        Ok(IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(ip) => v4(ip),
            None => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
        },
        Err(_) => !host.is_empty() && (!host.contains('.') || [".localhost", ".local", ".lan", ".internal", ".home.arpa"].iter().any(|s| host.ends_with(s))),
    }
}

fn with_key(app: &AppHandle, p: &Provider, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    match stored_key(app, p.id) {
        Some(key) => req.bearer_auth(key),
        None => req,
    }
}

fn known(id: &str) -> Result<(), String> {
    if crate::decide::BACKENDS.iter().any(|b| b.key_id == id) || PROVIDERS.iter().any(|p| p.id == id) {
        Ok(())
    } else {
        Err(format!("unknown key slot {id}"))
    }
}

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, id).map_err(|e| e.to_string())
}

static KEYCHAIN_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn stored_key(app: &AppHandle, id: &str) -> Option<String> {
    if let Some(k) = key_file::read(app, id) {
        return Some(k);
    }
    let e = entry(id).ok()?;
    match e.get_password() {
        Ok(k) => Some(k),
        Err(keyring::Error::NoEntry) => None,
        Err(err) => {
            log::warn!("ai: could not read {id} key from OS store: {err}");
            #[cfg(target_os = "macos")]
            if !KEYCHAIN_WARNED.swap(true, std::sync::atomic::Ordering::AcqRel) {
                use tauri::Emitter;
                let _ = app.emit(
                    "keychain:warning",
                    "macOS Keychain blocked access to saved keys (common after an ad-hoc app update). Re-enter your keys or allow access in Keychain Access.",
                );
            }
            let _ = (&KEYCHAIN_WARNED, app);
            None
        }
    }
}

pub(crate) fn stored_keys(app: &AppHandle) -> Vec<String> {
    let mut ids: Vec<&str> = crate::decide::BACKENDS.iter().map(|b| b.key_id).chain(PROVIDERS.iter().map(|p| p.id)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().filter_map(|id| stored_key(app, id)).collect()
}

/// Last four characters, so the user can tell which key is stored.
pub(crate) fn hint(key: &str) -> String {
    key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()
}

/// Windows Credential Manager can refuse a write outright (error 8 when its
/// store is full). DPAPI encrypts for the same Windows account that Credential
/// Manager does, without the store's limits.
#[cfg(windows)]
mod key_file {
    use std::path::PathBuf;

    use tauri::{AppHandle, Manager};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

    fn path(app: &AppHandle, id: &str) -> Option<PathBuf> {
        Some(app.path().app_config_dir().ok()?.join("keys").join(format!("{id}.dpapi")))
    }

    pub fn read(app: &AppHandle, id: &str) -> Option<String> {
        let data = std::fs::read(path(app, id)?).ok()?;
        String::from_utf8(dpapi(&data, false).ok()?).ok()
    }

    pub fn write(app: &AppHandle, id: &str, key: &str) -> Result<(), String> {
        let path = path(app, id).ok_or("no config dir")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let data = dpapi(key.as_bytes(), true).map_err(|e| format!("encrypting the key: {e}"))?;
        if !crate::art::write_atomic(&path, &data) {
            return Err(format!("{}: could not write key", path.display()));
        }
        Ok(())
    }

    pub fn remove(app: &AppHandle, id: &str) {
        if let Some(path) = path(app, id) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub(super) fn dpapi(data: &[u8], protect: bool) -> std::io::Result<Vec<u8>> {
        let blob = |d: &[u8]| CRYPT_INTEGER_BLOB { cbData: d.len() as u32, pbData: d.as_ptr() as *mut u8 };
        let input = blob(data);
        let entropy = blob(super::SERVICE.as_bytes());
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` and `entropy` point into slices that outlive the call,
        // and neither function writes through them. On success Windows allocates
        // `out`, which is copied and then released with LocalFree.
        unsafe {
            let ok = if protect {
                CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Ok(bytes)
        }
    }
}

#[cfg(not(windows))]
mod key_file {
    use tauri::AppHandle;

    pub fn read(_: &AppHandle, _: &str) -> Option<String> {
        None
    }

    pub fn remove(_: &AppHandle, _: &str) {}
}

#[derive(Serialize)]
pub struct ProviderStatus {
    id: &'static str,
    label: &'static str,
    kind: ApiKind,
    /// HTTP providers only.
    base_url: Option<String>,
    default_base: Option<&'static str>,
    needs_key: bool,
    keys_url: Option<&'static str>,
    has_key: bool,
    key_hint: Option<String>,
    /// CLI providers only.
    agent: Option<AgentStatus>,
    login: Option<&'static str>,
    install: Option<&'static str>,
    /// The vendor's install command, run in a terminal from the settings page.
    install_command: Option<&'static str>,
    /// Usable now, as far as the app can tell.
    ready: bool,
}

/// The CLIs first, then Ollama. `refresh` checks the CLIs again instead of
/// using what was found earlier; the CLIs in `skip` are switched off and never started.
#[tauri::command]
pub async fn ai_providers(app: AppHandle, refresh: Option<bool>, only: Option<String>, skip: Option<Vec<String>>) -> Vec<ProviderStatus> {
    let skip: Vec<Cli> = skip.unwrap_or_default().iter().filter_map(|id| Cli::from_id(id)).collect();
    let found = agent::statuses(&app, refresh.unwrap_or(false), only.as_deref().and_then(Cli::from_id), &skip).await;
    let agents = CLIS.into_iter().map(|cli: Cli| {
        let status = found.get(&cli).cloned().unwrap_or_default();
        ProviderStatus {
            id: cli.id(),
            label: cli.label(),
            kind: ApiKind::Agent,
            base_url: None,
            default_base: None,
            needs_key: false,
            keys_url: None,
            has_key: false,
            key_hint: None,
            ready: status.installed && status.error.is_none() && status.signed_in != Some(false),
            agent: Some(status),
            login: cli.login(),
            install: Some(cli.install()),
            install_command: cli.install_command(),
        }
    });
    let http = PROVIDERS.iter().map(|p| {
        let base = base_url(&app, p);
        let key = stored_key(&app, p.id);
        ProviderStatus {
            id: p.id,
            label: p.label,
            kind: ApiKind::OpenAiCompatible,
            ready: base.is_some() && (!p.needs_key || key.is_some()),
            base_url: base,
            default_base: p.default_base,
            needs_key: p.needs_key,
            keys_url: p.keys_url,
            has_key: key.is_some(),
            key_hint: key.as_deref().map(hint),
            agent: None,
            login: None,
            install: None,
            install_command: None,
        }
    });
    agents.chain(http).collect()
}

#[tauri::command]
pub async fn ai_key_set(app: AppHandle, provider: String, key: String) -> Result<(), String> {
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("key is empty".into());
    }
    known(&provider)?;
    tauri::async_runtime::spawn_blocking(move || store_secret(&app, &provider, &key))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn store_secret(app: &AppHandle, id: &str, secret: &str) -> Result<(), String> {
    let entry = entry(id)?;
    let err = match entry.set_password(secret) {
        Ok(()) => {
            key_file::remove(app, id);
            return Ok(());
        }
        Err(e) => e,
    };
    #[cfg(windows)]
    if matches!(err, keyring::Error::PlatformFailure(_) | keyring::Error::NoStorageAccess(_) | keyring::Error::TooLong(..)) {
        let reason = keyring_error(err);
        key_file::write(app, id, secret).map_err(|e| format!("{reason} Saving it to an encrypted file instead also failed: {e}"))?;
        log::warn!("ai: Credential Manager refused the {id} key ({reason}); saved it to an encrypted file instead");
        let _ = entry.delete_credential();
        return Ok(());
    }
    Err(keyring_error(err))
}

/// keyring's own errors leave out the fix: on Linux, that a D-Bus Secret
/// Service has to be running; on Windows, what error 8 means.
fn keyring_error(e: keyring::Error) -> String {
    if cfg!(target_os = "linux") {
        return format!("{e}. Storing a key needs a Secret Service (gnome-keyring or KWallet) on the session bus.");
    }
    #[cfg(windows)]
    if let keyring::Error::PlatformFailure(inner) = &e {
        if inner.downcast_ref::<keyring::windows::Error>().is_some_and(|w| w.0 == 8) {
            return format!(
                "{e}. Windows Credential Manager refused to save the key, which usually means its store is full. \
                 Remove entries you no longer need under Credential Manager > Windows Credentials > Generic Credentials, then try again."
            );
        }
    }
    format!("{e}.")
}

#[tauri::command]
pub async fn ai_key_clear(app: AppHandle, provider: String) -> Result<(), String> {
    known(&provider)?;
    tauri::async_runtime::spawn_blocking(move || clear_secret(&app, &provider))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn clear_secret(app: &AppHandle, id: &str) -> Result<(), String> {
    key_file::remove(app, id);
    match entry(id)?.delete_credential() {
        Ok(()) => Ok(()),
        // Clearing a key that was never stored is a success from the UI's side.
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Override a provider's base URL. An empty string resets it to the default.
#[tauri::command]
pub fn ai_base_set(app: AppHandle, provider: String, base_url: String) -> Result<(), String> {
    let p = find(&provider)?;
    let url = base_url.trim().trim_end_matches('/').to_string();
    if !url.is_empty() {
        check_address(&url)?;
    }
    let state = app.state::<AiState>();
    let snapshot = {
        let mut bases = state.bases.lock().unwrap();
        if url.is_empty() || Some(url.as_str()) == p.default_base {
            bases.remove(p.id);
        } else {
            bases.insert(p.id.to_string(), url);
        }
        bases.clone()
    };
    write_bases(&app, &snapshot)
}

#[derive(Serialize, Clone)]
pub struct ModelInfo {
    pub(crate) id: String,
    pub(crate) label: String,
    /// The effort levels this model takes; empty hides the selector.
    pub(crate) efforts: Vec<String>,
    /// Current-generation, or one generation back. The UI groups these first.
    pub(crate) recommended: bool,
    /// Offers a faster service tier (Claude fast mode, Codex's fast tier, Cursor's fast option).
    pub(crate) fast: bool,
    /// Short provider note or warning shown in the picker and settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
    /// True when the provider blocks this model through this integration.
    #[serde(default)]
    pub(crate) unavailable: bool,
    /// Whether the model reads images; None when the provider does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) images: Option<bool>,
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<RawModel>,
}

#[derive(Deserialize)]
struct RawModel {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    created: Option<i64>,
    #[serde(default)]
    supported_parameters: Vec<String>,
    #[serde(default)]
    architecture: Option<Architecture>,
}

#[derive(Deserialize)]
struct Architecture {
    #[serde(default)]
    input_modalities: Vec<String>,
}

/// Endpoints that are not chat models, such as embeddings.
fn is_chat_model(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    const EXCLUDE: &[&str] = &["embed", "whisper", "tts", "rerank", "guard", "clip", "bge-", "nomic"];
    !EXCLUDE.iter().any(|bad| l.contains(bad))
}

/// Widely used current models, grouped at the top of the picker.
fn is_recommended(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    const CURRENT: &[&str] = &[
        "claude-sonnet-5", "claude-opus-5", "claude-fable-5", "claude-haiku-5",
        "claude-sonnet-4", "claude-opus-4", "gpt-6", "gpt-5", "gpt-4.1", "gemini-4", "gemini-3", "gemini-2.5",
        "llama-4", "llama3.3", "deepseek-v4", "deepseek-v3", "deepseek-r1", "qwen3", "qwen4", "gemma4", "gemma-4",
        "granite4", "mistral-large", "kimi-k2", "kimi-k3", "glm-4", "glm-5", "gpt-oss",
    ];
    CURRENT.iter().any(|c| l.contains(c))
}

/// Reasoning models take an effort setting. Matched on id because Ollama does
/// not advertise the capability in its model list.
fn effort_capable(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    l.contains("deepseek-r")
        || l.contains("qwq")
        || l.contains("thinking")
        || l.contains("gpt-oss")
        || l.contains("claude-sonnet-4")
        || l.contains("claude-sonnet-5")
        || l.contains("claude-opus-4")
        || l.contains("claude-opus-5")
        || l.contains("claude-fable-")
        || l.contains("claude-haiku-5")
        || l.contains("/o3")
        || l.contains("/o4")
}

const OPENROUTER_FREE_NOTE: &str = "Free tier: rate-limited; may require allowing free providers in OpenRouter privacy settings.";

fn is_openrouter_free(id: &str) -> bool {
    id == "openrouter/free" || id.ends_with(":free")
}

fn supports_param(params: &[String], name: &str) -> bool {
    params.iter().any(|p| p.eq_ignore_ascii_case(name))
}

fn parse_http_models(provider_id: &str, text: &str) -> Result<Vec<ModelInfo>, String> {
    let list: ModelList = serde_json::from_str(text).map_err(|e| format!("unexpected model list: {e}"))?;
    let mut raw: Vec<RawModel> = list
        .data
        .into_iter()
        .filter(|m| is_chat_model(&m.id))
        .filter(|m| provider_id != "openrouter" || m.supported_parameters.is_empty() || supports_param(&m.supported_parameters, "tools"))
        .collect();
    raw.sort_by(|a, b| b.created.unwrap_or(0).cmp(&a.created.unwrap_or(0)).then_with(|| a.id.cmp(&b.id)));
    Ok(raw
        .into_iter()
        .map(|m| {
            let reasoning = effort_capable(&m.id)
                || supports_param(&m.supported_parameters, "reasoning")
                || supports_param(&m.supported_parameters, "include_reasoning");
            let note = (provider_id == "openrouter" && is_openrouter_free(&m.id)).then(|| OPENROUTER_FREE_NOTE.to_string());
            ModelInfo {
                efforts: if reasoning { ["none", "low", "medium", "high"].map(String::from).to_vec() } else { Vec::new() },
                recommended: is_recommended(&m.id),
                fast: false,
                note,
                unavailable: false,
                images: m.architecture.as_ref().filter(|a| !a.input_modalities.is_empty()).map(|a| supports_param(&a.input_modalities, "image")),
                label: m.name.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| m.id.clone()),
                id: m.id,
            }
        })
        .collect())
}

/// Load a local Ollama model into memory ahead of the first message and keep
/// it there for a while. Ollama loads on first use, which for a 6 GB model is
/// tens of seconds the user would otherwise wait on their first question.
/// Returns the load time in milliseconds.
#[tauri::command]
pub async fn ai_warm_model(app: AppHandle, provider: String, model: String) -> Result<u64, String> {
    ollama_keep(&app, &provider, &model, serde_json::json!("30m")).await
}

#[tauri::command]
pub async fn ai_unload_model(app: AppHandle, provider: String, model: String) -> Result<(), String> {
    ollama_keep(&app, &provider, &model, serde_json::json!(0)).await.map(|_| ())
}

/// Whether an Ollama model reads images; its model list does not say.
#[tauri::command]
pub async fn ai_model_images(app: AppHandle, provider: String, model: String) -> Option<bool> {
    let p = find(&provider).ok().filter(|p| p.id == "ollama-local")?;
    let base = require_base(&app, p).ok()?;
    let root = base.trim_end_matches('/').trim_end_matches("/v1").to_string();
    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().ok()?;
    let req = client.post(format!("{root}/api/show")).header("content-type", "application/json").body(serde_json::json!({ "model": model }).to_string());
    let text = with_key(&app, p, req).send().await.ok()?.text().await.ok()?;
    let show: serde_json::Value = serde_json::from_str(&text).ok()?;
    show["capabilities"].as_array().map(|c| c.iter().any(|x| x == "vision"))
}

/// Ollama's `/api/generate` with no prompt loads `model` for `keep_alive`; 0 unloads it.
async fn ollama_keep(app: &AppHandle, provider: &str, model: &str, keep_alive: serde_json::Value) -> Result<u64, String> {
    let app = app.clone();
    let p = find(provider)?;
    // The native API lives beside the OpenAI-compatible one, without /v1.
    let base = require_base(&app, p)?;
    let root = base.trim_end_matches('/').trim_end_matches("/v1").to_string();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;
    let t0 = std::time::Instant::now();
    let req = client
        .post(format!("{root}/api/generate"))
        .header("content-type", "application/json")
        .body(serde_json::json!({ "model": model, "keep_alive": keep_alive }).to_string());
    let res = with_key(&app, p, req)
        .send()
        .await
        .map_err(|e| format!("could not reach Ollama: {e}"))?;
    if !res.status().is_success() {
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Ollama could not load {model}: {}", body.chars().take(200).collect::<String>()));
    }
    Ok(t0.elapsed().as_millis() as u64)
}

#[tauri::command]
pub async fn ai_models(app: AppHandle, provider: String, refresh: Option<bool>) -> Result<Vec<ModelInfo>, String> {
    if let Some(cli) = Cli::from_id(&provider) {
        return agent::models(&app, cli, refresh.unwrap_or(false)).await;
    }
    let p = find(&provider)?;
    let base = require_base(&app, p)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let res = with_key(&app, p, client.get(format!("{base}/models"))).send().await.map_err(|e| e.to_string())?;
    let status = res.status();
    if !status.is_success() {
        let fix = if matches!(status.as_u16(), 401 | 403) { " Check the API key in Settings > Assistant." } else { "" };
        return Err(format!("{} returned {status}.{fix}", p.label));
    }
    let text = res.text().await.map_err(|e| e.to_string())?;
    parse_http_models(p.id, &text).map_err(|e| format!("unexpected model list from {}: {e}", p.label))
}

/// One event in a streamed response. The webview reassembles these into a
/// `Response` so the AI SDK sees an ordinary `fetch`.
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    Head { status: u16 },
    /// A run of response body text, split on UTF-8 boundaries rather than on
    /// SSE events: the client buffers and splits on a blank line itself.
    Chunk { text: String },
    Done,
    Error { message: String },
}

/// Request headers the webview may set. Anything else is dropped so the panel
/// cannot rewrite the host.
const FORWARDABLE: &[&str] = &["content-type", "accept"];

/// Make a request to `provider` at `path` and stream the response body back
/// over `on_event`.
///
/// `path` is joined to the provider's configured base URL. The webview never
/// supplies a host, so it cannot aim a request at a server of its choosing.
#[tauri::command]
pub async fn ai_chat_stream(
    app: AppHandle,
    provider: String,
    path: String,
    body: String,
    headers: Vec<(String, String)>,
    on_event: Channel<StreamEvent>,
) -> Result<(), String> {
    let p = find(&provider)?;
    if !path.starts_with('/') || path.starts_with("//") || path.contains("://") || path.contains("..") {
        return Err(format!("bad path {path}"));
    }
    let base = require_base(&app, p)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;

    // The base and the caller's path are concatenated, so exactly one of them
    // carries the version segment. Collapse it if both do: the request would
    // otherwise 404 with nothing to say why.
    let url = format!("{base}{path}").replace("/v1/v1/", "/v1/");
    let mut req = with_key(&app, p, client.post(url).body(body));
    if p.id == "openrouter" {
        req = req.header("HTTP-Referer", "https://pobredux.com").header("X-Title", "PoB Redux");
    }
    for (name, value) in headers {
        if FORWARDABLE.contains(&name.to_ascii_lowercase().as_str()) {
            req = req.header(name, value);
        }
    }

    let mut res = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            let _ = on_event.send(StreamEvent::Error { message: e.to_string() });
            return Ok(());
        }
    };

    on_event
        .send(StreamEvent::Head { status: res.status().as_u16() })
        .map_err(|e| e.to_string())?;

    let mut pending: Vec<u8> = Vec::new();
    loop {
        match res.chunk().await {
            Ok(Some(bytes)) => {
                pending.extend_from_slice(&bytes);
                let mut text = String::new();
                loop {
                    match std::str::from_utf8(&pending) {
                        Ok(s) => {
                            text.push_str(s);
                            pending.clear();
                            break;
                        }
                        Err(e) => {
                            let valid = e.valid_up_to();
                            if valid > 0 {
                                text.push_str(&String::from_utf8_lossy(&pending[..valid]));
                                pending.drain(..valid);
                            }
                            if let Some(bad) = e.error_len() {
                                text.push('\u{FFFD}');
                                pending.drain(..bad);
                            } else {
                                break;
                            }
                        }
                    }
                }
                if !text.is_empty() && on_event.send(StreamEvent::Chunk { text }).is_err() {
                    return Ok(());
                }
            }
            Ok(None) => {
                if !pending.is_empty() {
                    let text = String::from_utf8_lossy(&pending).into_owned();
                    let _ = on_event.send(StreamEvent::Chunk { text });
                }
                break;
            }
            Err(e) => {
                let _ = on_event.send(StreamEvent::Error { message: e.to_string() });
                return Ok(());
            }
        }
    }
    let _ = on_event.send(StreamEvent::Done);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_address, effort_capable, find, PROVIDERS};

    #[test]
    fn only_known_providers_resolve() {
        assert!(find("ollama-local").is_ok());
        assert!(find("llamacpp-local").is_ok());
        assert!(find("openrouter").is_ok());
        assert!(find("openai-compatible").is_ok());
        assert!(find("anthropic").is_err());
        assert!(find("evil.example.com").is_err());
        assert!(find("").is_err());
    }

    #[test]
    fn plain_http_stays_on_the_local_network() {
        for ok in [
            "https://api.example.com/v1",
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
            "http://192.168.1.20:4000/v1",
            "http://10.0.0.2",
            "http://100.100.4.2:8000",
            "http://[fd00::2]:8000",
            "http://gpu-box:8009",
            "http://nas.local/v1",
        ] {
            assert!(check_address(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://api.example.com/v1",
            "http://8.8.8.8",
            "http://100.128.0.1",
            "http://localhost.example.com",
            "http://localhost@example.com/v1",
            "http://127.0.0.1.example.com",
            "http://[2001:db8::1]",
            "http://[::ffff:8.8.8.8]",
            "ftp://localhost",
            "localhost:8080",
            "",
        ] {
            assert!(check_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_default_base_is_absolute() {
        for p in PROVIDERS {
            let Some(base) = p.default_base else { continue };
            assert!(check_address(base).is_ok(), "{}", p.id);
            assert!(!base.ends_with('/'), "{} base has a trailing slash", p.id);
        }
    }

    #[test]
    fn key_slots_are_the_decision_backends_and_http_providers() {
        assert!(super::known("typesafe").is_ok());
        assert!(super::known("openrouter").is_ok());
        assert!(super::known("ollama-local").is_ok());
        assert!(super::known("openai-compatible").is_ok());
        assert!(super::known("anthropic").is_err());
        assert!(super::known("claude").is_err());
        for p in PROVIDERS {
            let shared = crate::decide::BACKENDS.iter().any(|b| b.key_id == p.id);
            assert!(!shared || p.id == "openrouter", "{} shares a key slot with a decision backend", p.id);
        }
    }

    #[test]
    fn non_chat_endpoints_are_filtered_out() {
        for id in ["nomic-embed-text", "bge-m3", "llama-guard3"] {
            assert!(!super::is_chat_model(id), "{id} should be filtered");
        }
        for id in ["qwen3-vl:8b-instruct", "llama3.3:70b", "deepseek-v3"] {
            assert!(super::is_chat_model(id), "{id} should be kept");
        }
    }

    #[test]
    fn a_doubled_version_segment_collapses() {
        let join = |base: &str, path: &str| format!("{base}{path}").replace("/v1/v1/", "/v1/");
        assert_eq!(
            join("http://localhost:11434/v1", "/v1/chat/completions"),
            "http://localhost:11434/v1/chat/completions"
        );
        assert_eq!(
            join("http://localhost:11434/v1", "/chat/completions"),
            "http://localhost:11434/v1/chat/completions"
        );
    }

    #[test]
    fn effort_matches_reasoning_models_only() {
        assert!(effort_capable("deepseek-r1:70b"));
        assert!(effort_capable("gpt-oss:20b"));
        assert!(effort_capable("anthropic/claude-opus-5-6"));
        assert!(!effort_capable("llama3.2"));
        assert!(!effort_capable("qwen3-vl:8b-instruct"));
    }

    #[test]
    fn openrouter_filters_non_tool_models_and_notes_free_tier() {
        let raw = r#"{"data":[
            {"id":"google/gemma-4-31b-it:free","name":"Gemma 4 (free)","supported_parameters":["tools","reasoning"]},
            {"id":"vendor/no-tools:free","name":"No Tools","supported_parameters":["temperature"]},
            {"id":"anthropic/claude-sonnet-5.6","name":"Claude Sonnet 5.6","supported_parameters":["tools","reasoning"]}
        ]}"#;
        let models = super::parse_http_models("openrouter", raw).expect("parsed");
        assert_eq!(models.len(), 2);
        let free = models.iter().find(|m| m.id == "google/gemma-4-31b-it:free").unwrap();
        assert!(free.note.as_deref().unwrap_or("").contains("Free tier"));
        assert!(!free.efforts.is_empty());
        assert!(!free.unavailable);
        let paid = models.iter().find(|m| m.id == "anthropic/claude-sonnet-5.6").unwrap();
        assert!(paid.note.is_none());
        assert!(paid.recommended);
    }

    /// The OS credential store is reachable and round-trips. Uses a throwaway
    /// service name so it can never touch a key the user actually stored.
    #[test]
    fn os_store_round_trips() {
        // A headless CI runner has no D-Bus secret service for keyring to reach,
        // so there is nothing to round-trip through. Still runs on a real desktop.
        if cfg!(target_os = "linux") && std::env::var_os("CI").is_some() {
            return;
        }
        let e = keyring::Entry::new("dev.pobredux.desktop.selftest", "probe").expect("open entry");
        let _ = e.delete_credential();
        e.set_password("secret-value-1234").expect("set");
        assert_eq!(e.get_password().expect("get"), "secret-value-1234");
        e.delete_credential().expect("delete");
        assert!(matches!(e.get_password(), Err(keyring::Error::NoEntry)));
    }

    #[cfg(windows)]
    #[test]
    fn key_file_encryption_round_trips() {
        let sealed = super::key_file::dpapi(b"sk-or-v1-secret", true).expect("protect");
        assert!(!sealed.windows(15).any(|w| w == b"sk-or-v1-secret"));
        assert_eq!(super::key_file::dpapi(&sealed, false).expect("unprotect"), b"sk-or-v1-secret");
    }

    #[cfg(windows)]
    #[test]
    fn full_credential_store_gets_advice() {
        let e = keyring::Error::PlatformFailure(Box::new(keyring::windows::Error(8)));
        assert!(super::keyring_error(e).contains("Generic Credentials"));
        let e = keyring::Error::PlatformFailure(Box::new(keyring::windows::Error(5)));
        assert_eq!(super::keyring_error(e), "Platform secure storage failure: Windows error code 5.");
    }
}
