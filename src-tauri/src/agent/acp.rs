//! Agents that speak the Agent Client Protocol (JSON-RPC 2.0 over stdio):
//! Cursor, Grok, OpenCode and Antigravity.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::watch;

use super::rpc::{Conn, Handler};
use super::which::Launch;
use super::{AgentEvent, AgentStatus, Outcome, Session};
use crate::ai::ModelInfo;
use crate::threads::Image;

const SERVER: &str = "pobredux";
const OPENCODE_FREE: &str = "OpenCode's free models only work inside OpenCode itself. Pick a model from a provider you signed in to.";

enum Check {
    CursorAbout,
    GrokModels,
    OpenCodeAuth,
    Session,
    Unknown,
}

/// How one ACP agent is started and signed in.
pub(crate) struct Spec {
    name: &'static str,
    args: &'static [&'static str],
    /// Sent to `authenticate`; the agent's own saved login backs it.
    auth: Option<&'static str>,
    /// An API key in this variable switches `authenticate` to the second method.
    key: Option<(&'static str, &'static str)>,
    env: &'static [(&'static str, &'static str)],
    /// The terminal command that signs in; `None` when the app runs the sign-in itself.
    login: Option<&'static str>,
    check: Check,
    /// A vendor request that lists models when `session/new` does not.
    list_models: Option<&'static str>,
    /// Copilot ends the turn on a refusal but carries on after an error.
    refuse_with_error: bool,
}

pub(crate) static CURSOR: Spec = Spec {
    name: "Cursor",
    args: &["acp"],
    auth: Some("cursor_login"),
    key: None,
    env: &[],
    login: Some("cursor-agent login"),
    check: Check::CursorAbout,
    list_models: Some("cursor/list_available_models"),
    refuse_with_error: false,
};

pub(crate) static GROK: Spec = Spec {
    name: "Grok",
    args: &["--permission-mode", "default", "agent", "stdio"],
    auth: Some("cached_token"),
    key: Some(("XAI_API_KEY", "xai.api_key")),
    env: &[("GROK_OAUTH2_REFERRER", "pob-redux")],
    login: Some("grok login"),
    check: Check::GrokModels,
    list_models: None,
    refuse_with_error: false,
};

/// OpenCode allows its own tools unless told otherwise; this leaves only ours.
pub(crate) static OPENCODE: Spec = Spec {
    name: "OpenCode",
    args: &["acp"],
    auth: Some("opencode-login"),
    key: None,
    env: &[("OPENCODE_CONFIG_CONTENT", r#"{"tools":{"*":false,"pobredux_*":true},"permission":{"*":"deny","pobredux_*":"allow"}}"#)],
    login: Some("opencode auth login"),
    check: Check::OpenCodeAuth,
    list_models: None,
    refuse_with_error: false,
};

pub(crate) static COPILOT: Spec = Spec {
    name: "Copilot",
    args: &["--acp", "--disable-builtin-mcps", "--no-ask-user", "--allow-tool=pobredux"],
    auth: None,
    key: None,
    env: &[],
    login: Some("copilot login"),
    check: Check::Session,
    list_models: None,
    refuse_with_error: true,
};

pub(crate) static KIMI: Spec = Spec {
    name: "Kimi",
    args: &["acp"],
    auth: None,
    key: None,
    env: &[],
    login: Some("kimi login"),
    check: Check::Session,
    list_models: None,
    refuse_with_error: false,
};

/// Google's CLI only offers HTTP MCP servers with a worker process per session.
pub(crate) static ANTIGRAVITY: Spec = Spec {
    name: "Antigravity",
    args: &["acp", "--process-per-session", "--include-default-customizations=false", "--disable-telemetry"],
    auth: None,
    key: None,
    env: &[],
    login: Some("agy acp --login"),
    check: Check::Session,
    list_models: None,
    refuse_with_error: false,
};

/// The standalone server older releases downloaded, run with a private profile by `antigravity.rs`.
pub(crate) static ANTIGRAVITY_LEGACY: Spec = Spec {
    name: "Antigravity",
    args: &[],
    auth: Some("oauth-personal"),
    key: None,
    env: &[],
    login: None,
    check: Check::Unknown,
    list_models: None,
    refuse_with_error: false,
};

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect()).unwrap_or_default()
}

fn strip_ansi(s: &str) -> String {
    let re = regex::Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").expect("valid regex");
    re.replace_all(s, "").into_owned()
}

pub(crate) async fn auth(spec: &Spec, launch: &Launch, status: &mut AgentStatus) -> Option<Vec<ModelInfo>> {
    let run = |args: &'static [&'static str]| launch.output(args, Duration::from_secs(15));
    match spec.check {
        Check::CursorAbout => {
            let Ok((out, err, _)) = run(&["about", "--format", "json"]).await else { return None };
            let text = format!("{out}\n{err}");
            if let Ok(v) = serde_json::from_str::<Value>(out.trim()) {
                status.signed_in = Some(v["userEmail"].as_str().is_some_and(|e| !e.is_empty()));
                status.account = v["subscriptionTier"].as_str().filter(|t| !t.is_empty()).map(|t| format!("Cursor {}", title_case(t)));
            } else if text.to_ascii_lowercase().contains("not logged in") || text.to_ascii_lowercase().contains("login required") {
                status.signed_in = Some(false);
            }
            None
        }
        Check::GrokModels => {
            let Ok((out, err, ok)) = run(&["models"]).await else { return None };
            let text = strip_ansi(&format!("{out}\n{err}")).to_ascii_lowercase();
            status.signed_in = Some(ok && !text.contains("not logged in") && !text.contains("not authenticated"));
            status.account = Some(if std::env::var_os("XAI_API_KEY").is_some() { "xAI API key" } else { "Grok account" }.into());
            None
        }
        Check::OpenCodeAuth => {
            // 2.x dropped the counted text and 1.x rejects --format; --standalone reads our env.
            let (total, names) = if status.version.as_deref().and_then(major).is_some_and(|m| m >= 2) {
                let Ok((out, _, true)) = launch.output(&["auth", "list", "--format", "json", "--standalone"], Duration::from_secs(30)).await else { return None };
                let Some(found) = opencode2_accounts(&out) else { return None };
                found
            } else {
                let Ok((out, err, _)) = run(&["auth", "list"]).await else { return None };
                opencode_accounts(&strip_ansi(&format!("{out}\n{err}")))
            };
            status.signed_in = Some(total > 0);
            status.account = (!names.is_empty()).then(|| names.join(", "));
            None
        }
        Check::Session => {
            let temp = std::env::temp_dir();
            let probe = open(spec, launch, &temp, json!([]), Vec::new(), false);
            let opened = match tokio::time::timeout(Duration::from_secs(60), probe).await {
                Ok(r) => r,
                Err(_) => {
                    status.error = Some(format!("{} did not respond within 60s.", spec.name));
                    return None;
                }
            };
            match opened {
                Ok((conn, session, images)) => {
                    let cached = models_from_session(spec, &session, images);
                    if let Some(id) = session["sessionId"].as_str() {
                        let _ = conn.rpc.request_for("session/close", json!({ "sessionId": id }), Some(Duration::from_secs(2))).await;
                    }
                    status.signed_in = Some(true);
                    (!cached.is_empty()).then_some(cached)
                }
                Err(e) if e == signed_out(spec) => {
                    status.signed_in = Some(false);
                    None
                }
                Err(e) => {
                    status.error = Some(e);
                    None
                }
            }
        }
        Check::Unknown => None,
    }
}

fn auth_error(e: &str) -> bool {
    let e = e.to_ascii_lowercase();
    ["authentication required", "authorization is required", "api key is missing", "not logged in", "login required", "unauthenticated"]
        .iter()
        .any(|s| e.contains(s))
}

/// Stored credentials plus provider keys found in the environment, and their provider names.
fn opencode_accounts(text: &str) -> (u32, Vec<String>) {
    let count = |word: &str| {
        regex::Regex::new(&format!(r"(\d+)\s+{word}")).ok().and_then(|re| re.captures(text).and_then(|c| c[1].parse::<u32>().ok())).unwrap_or(0)
    };
    let names = text
        .lines()
        .filter_map(|l| l.trim_start_matches(['│', ' ']).strip_prefix('●'))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect();
    (count("credential") + count("environment variable"), names)
}

/// `auth list --format json` lists only integrations with a stored or environment connection.
fn opencode2_accounts(out: &str) -> Option<(u32, Vec<String>)> {
    let list: Vec<Value> = serde_json::from_str(out.trim()).ok()?;
    let names: Vec<String> = list.iter().filter_map(|i| i["name"].as_str().or(i["id"].as_str()).map(str::to_string)).collect();
    Some((list.len() as u32, names))
}

fn major(version: &str) -> Option<u32> {
    let start = version.find(|c: char| c.is_ascii_digit())?;
    version[start..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn option_id(options: &[Value], kinds: [&str; 2], fallback: &str) -> Value {
    kinds.iter().find_map(|k| options.iter().find(|o| o["kind"] == *k)).map(|o| o["optionId"].clone()).unwrap_or_else(|| json!(fallback))
}

fn is_allowed_mcp_call(call: &Value, allowed: &[String]) -> bool {
    let is_mcp = call["_meta"]["is_mcp_tool_call"] == true;
    let kind = call["kind"].as_str().unwrap_or("");
    let name = call["name"].as_str().unwrap_or("");
    // Antigravity wraps MCP calls as `call_mcp_tool` with PascalCase fields and `kind: "execute"`.
    if name == "call_mcp_tool" {
        if !is_mcp && !matches!(kind, "" | "execute") {
            return false;
        }
        let field = |key: &str| match (
            call["rawInput"].get(key).and_then(Value::as_str),
            call["args"].get(key).and_then(Value::as_str),
        ) {
            (Some(a), Some(b)) if a == b => Some(a),
            (Some(_), Some(_)) => None,
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let server = field("ServerName").unwrap_or("").to_ascii_lowercase();
        let tool = field("ToolName").unwrap_or("");
        return server == SERVER && allowed.iter().any(|t| t == tool);
    }
    if !is_mcp && matches!(kind, "execute" | "edit" | "delete" | "read" | "write" | "move" | "fetch" | "search") {
        return false;
    }
    let title = call["title"].as_str().unwrap_or("");
    let server = call["rawInput"]["server"].as_str().unwrap_or("").to_ascii_lowercase();
    let title_lower = title.to_ascii_lowercase();
    let from_server = server == SERVER
        || name.starts_with(&format!("mcp__{SERVER}__"))
        || title_lower.contains(&format!("({SERVER} "))
        || title_lower.contains(&format!("({SERVER})"));
    allowed.iter().any(|t| {
        let qualified = format!("mcp__{SERVER}__{t}");
        if name == qualified || (name.is_empty() && title == qualified) {
            return true;
        }
        if (is_mcp || from_server) && (name == t || name.ends_with(&format!("__{t}"))) {
            return true;
        }
        if name.is_empty() && (is_mcp || from_server) {
            if let Some(rest) = title.strip_prefix(t.as_str()) {
                return rest.is_empty() || rest.starts_with(' ') || rest.starts_with('(');
            }
        }
        false
    })
}

fn handler(allowed: Vec<String>, refuse_with_error: bool) -> Handler {
    Box::new(move |method, params| {
        let method = method.trim_start_matches('_');
        match method {
            "session/request_permission" => {
                let ours = is_allowed_mcp_call(&params["toolCall"], &allowed);
                if !ours && refuse_with_error {
                    return json!({ "error": { "code": -32000, "message": "Only the PoB Redux tools are available here." } });
                }
                let options = params["options"].as_array().cloned().unwrap_or_default();
                let id = if ours {
                    option_id(&options, ["allow_once", "allow_always"], "allow-once")
                } else {
                    option_id(&options, ["reject_once", "reject_always"], "reject-once")
                };
                json!({ "result": { "outcome": { "outcome": "selected", "optionId": id } } })
            }
            "x.ai/ask_user_question" => json!({ "result": { "outcome": "cancelled" } }),
            "x.ai/exit_plan_mode" => json!({ "result": { "outcome": "abandoned", "feedback": "Plan mode is not available here. Answer directly." } }),
            "cursor/create_plan" => json!({ "result": { "accepted": false } }),
            _ => json!({ "error": { "code": -32601, "message": "Method not found" } }),
        }
    })
}

pub(crate) fn signed_out(spec: &Spec) -> String {
    match spec.login {
        Some(cmd) => format!("{} is not signed in. Run `{cmd}` in a terminal, then check again in the assistant settings.", spec.name),
        None => format!("{} is not signed in. Install its CLI under Settings > Assistant, then sign in.", spec.name),
    }
}

/// Start the agent and open a session; the reply also lists its models. Listing
/// models skips `authenticate`, which for some agents opens a browser sign-in.
async fn open(spec: &Spec, launch: &Launch, cwd: &std::path::Path, mcp: Value, allowed: Vec<String>, sign_in: bool) -> Result<(Conn, Value, bool), String> {
    let mut cmd = launch.command();
    cmd.current_dir(cwd).args(spec.args);
    for (k, v) in spec.env {
        cmd.env(k, v);
    }
    let conn = Conn::spawn(cmd, spec.name, true, handler(allowed, spec.refuse_with_error))?;
    let init = conn
        .rpc
        .request_for(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                    "session": { "configOptions": { "boolean": {} } },
                },
                "clientInfo": { "name": "pob-redux", "title": "PoB Redux", "version": env!("CARGO_PKG_VERSION") },
            }),
            Some(Duration::from_secs(180)),
        )
        .await
        .map_err(|e| conn.explain(e))?;
    let has_http = init["agentCapabilities"]["mcpCapabilities"]["http"].as_bool().unwrap_or(false);
    if mcp.as_array().is_some_and(|a| !a.is_empty()) && !has_http {
        return Err(format!("This version of {} cannot reach the build's tools (no HTTP MCP support). Update it and try again.", spec.name));
    }
    if sign_in {
        let method = match spec.key {
            Some((var, method)) if std::env::var_os(var).is_some_and(|v| !v.is_empty()) => Some(method),
            _ => spec.auth,
        };
        if let Some(method) = method.filter(|m| init["authMethods"].as_array().is_some_and(|list| list.iter().any(|a| a["id"] == *m))) {
            conn.rpc.request_for("authenticate", json!({ "methodId": method }), Some(Duration::from_secs(300))).await.map_err(|_| signed_out(spec))?;
        }
    }
    let session = conn
        .rpc
        .request_for("session/new", json!({ "cwd": cwd.to_string_lossy(), "mcpServers": mcp }), Some(Duration::from_secs(120)))
        .await
        .map_err(|e| if auth_error(&e) { signed_out(spec) } else { conn.explain(e) })?;
    Ok((conn, session, init["agentCapabilities"]["promptCapabilities"]["image"].as_bool().unwrap_or(false)))
}

struct Choice {
    id: String,
    label: String,
    efforts: Vec<String>,
}

fn efforts_of(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|e| e["value"].as_str().or(e["id"].as_str()).or(e.as_str()).map(str::to_string)).collect()
}

fn narrow_efforts(base: &str, effort_levels: &[String], available: &[&str]) -> Vec<String> {
    if available.is_empty() || effort_levels.is_empty() {
        return effort_levels.to_vec();
    }
    let matched: Vec<String> = effort_levels
        .iter()
        .filter(|e| available.iter().any(|id| *id == format!("{base}-{e}")))
        .cloned()
        .collect();
    if !matched.is_empty() {
        return matched;
    }
    if available.contains(&base) {
        return Vec::new();
    }
    effort_levels.to_vec()
}

/// The agent's models: a `model` config option, or the older `models` list
/// (whose entries may carry their own reasoning levels, as Grok's do).
fn model_choices(session: &Value) -> (Vec<Choice>, Option<String>) {
    let (effort_levels, _) = effort_option(session);
    let available: Vec<&str> = session["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["modelId"].as_str())
        .collect();
    if let Some(opt) = session["configOptions"].as_array().and_then(|o| o.iter().find(|c| c["category"] == "model" && c["type"] == "select")) {
        let mut out: Vec<Choice> = Vec::new();
        for o in opt["options"].as_array().into_iter().flatten() {
            for item in o["options"].as_array().cloned().unwrap_or_else(|| vec![o.clone()]) {
                // Copilot lists a model in more than one group.
                if let Some(v) = item["value"].as_str().filter(|v| out.iter().all(|c| c.id != *v)) {
                    let efforts = narrow_efforts(v, &effort_levels, &available);
                    out.push(Choice { id: v.into(), label: item["name"].as_str().unwrap_or(v).into(), efforts });
                }
            }
        }
        return (out, opt["id"].as_str().map(str::to_string));
    }
    let list = session["models"]["availableModels"].as_array().into_iter().flatten();
    let out = list
        .filter_map(|m| {
            let id = m["modelId"].as_str()?.to_string();
            let own = efforts_of(&m["_meta"]["reasoningEfforts"]);
            Some(Choice { label: m["name"].as_str().unwrap_or(&id).into(), efforts: if own.is_empty() { effort_levels.clone() } else { own }, id })
        })
        .collect();
    (out, None)
}

/// A fast-mode switch among the session's options, as Cursor offers: its id and whether it is a boolean.
fn fast_option(session: &Value) -> Option<(String, bool)> {
    let opt = session["configOptions"].as_array()?.iter().find(|c| {
        let id = c["id"].as_str().unwrap_or("").to_ascii_lowercase();
        let name = c["name"].as_str().unwrap_or("").to_ascii_lowercase();
        id == "fast" || name.contains("fast mode") || (c["category"] == "model_config" && id.contains("fast"))
    })?;
    Some((opt["id"].as_str()?.to_string(), opt["type"] == "boolean"))
}

/// The select value that turns a fast switch on or off.
fn fast_value(session: &Value, id: &str, on: bool) -> Option<String> {
    let opt = session["configOptions"].as_array()?.iter().find(|c| c["id"] == id)?;
    let words: &[&str] = if on { &["fast", "on", "true", "enabled"] } else { &["standard", "normal", "off", "false", "default", "disabled"] };
    opt["options"].as_array()?.iter().filter_map(|o| o["value"].as_str()).find(|v| words.iter().any(|w| v.to_ascii_lowercase().contains(w))).map(str::to_string)
}

fn current_model(session: &Value) -> Option<String> {
    session["configOptions"]
        .as_array()
        .and_then(|o| o.iter().find(|c| c["category"] == "model"))
        .and_then(|c| c["currentValue"].as_str())
        .or(session["models"]["currentModelId"].as_str())
        .map(str::to_string)
}

fn effort_option(session: &Value) -> (Vec<String>, Option<String>) {
    let Some(opt) = session["configOptions"].as_array().and_then(|o| o.iter().find(|c| c["category"] == "thought_level" && c["type"] == "select")) else {
        return (Vec::new(), None);
    };
    (efforts_of(&opt["options"]), opt["id"].as_str().map(str::to_string))
}

fn is_opencode_free(spec: &Spec, id: &str) -> bool {
    spec.name == "OpenCode" && id.starts_with("opencode/") && (id.ends_with("-free") || id == "opencode/big-pickle")
}

fn models_from_choices(spec: &Spec, session: &Value, choices: Vec<Choice>, images: bool) -> Vec<ModelInfo> {
    let current = current_model(session).filter(|m| !is_opencode_free(spec, m));
    let fallback_rec = if current.is_none() {
        choices.iter().find(|c| !is_opencode_free(spec, &c.id)).map(|c| c.id.clone())
    } else {
        None
    };
    let fast = fast_option(session).is_some();
    choices
        .into_iter()
        .map(|c| {
            let unavailable = is_opencode_free(spec, &c.id);
            let recommended = !unavailable
                && match (&current, &fallback_rec) {
                    (Some(m), _) => *m == c.id,
                    (None, Some(f)) => *f == c.id,
                    (None, None) => false,
                };
            ModelInfo {
                recommended,
                fast: fast && !unavailable,
                note: unavailable.then(|| OPENCODE_FREE.to_string()),
                unavailable,
                images: Some(images),
                id: c.id,
                label: c.label,
                efforts: c.efforts,
            }
        })
        .collect()
}

fn models_from_session(spec: &Spec, session: &Value, images: bool) -> Vec<ModelInfo> {
    let (choices, _) = model_choices(session);
    models_from_choices(spec, session, choices, images)
}

pub(crate) async fn models(spec: &Spec, launch: &Launch) -> Result<Vec<ModelInfo>, String> {
    let (conn, session, images) = open(spec, launch, &std::env::temp_dir(), json!([]), Vec::new(), false).await?;
    let (mut choices, _) = model_choices(&session);
    if choices.is_empty() {
        if let Some(method) = spec.list_models {
            if let Ok(v) = conn.rpc.request(method, json!({})).await {
                choices = v["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        let id = m["value"].as_str()?.to_string();
                        Some(Choice { label: m["name"].as_str().unwrap_or(&id).into(), id, efforts: Vec::new() })
                    })
                    .collect();
            }
        }
    }
    if let Some(id) = session["sessionId"].as_str() {
        let _ = conn.rpc.request_for("session/close", json!({ "sessionId": id }), Some(Duration::from_secs(2))).await;
    }
    Ok(models_from_choices(spec, &session, choices, images))
}

pub(crate) struct Proc {
    conn: Conn,
    session: String,
    choices: Value,
    model: Option<String>,
    effort: Option<String>,
    fast: Option<bool>,
    primed: bool,
    name: &'static str,
    images: bool,
}

impl Proc {
    pub async fn start(spec: &Spec, s: &Session, launch: &Launch, allowed: Vec<String>) -> Result<Self, String> {
        let mcp = json!([{
            "type": "http",
            "name": SERVER,
            "url": s.mcp_url,
            "headers": [{ "name": "Authorization", "value": format!("Bearer {}", s.mcp_token) }],
        }]);
        let (conn, session, images) = open(spec, launch, &s.dir, mcp, allowed, true).await?;
        let id = session["sessionId"].as_str().ok_or_else(|| format!("{} did not open a session", spec.name))?.to_string();
        let current = current_model(&session);
        Ok(Self { conn, session: id, choices: session, model: current, effort: None, fast: None, primed: false, name: spec.name, images })
    }

    /// Apply the chosen model and effort where the agent offers them.
    async fn configure(&mut self, s: &Session) {
        let cfg = s.config();
        let (models, model_opt) = model_choices(&self.choices);
        let Some(choice) = models.iter().find(|m| m.id == cfg.model) else { return };
        let initial_effort = cfg.effort.clone().filter(|e| choice.efforts.contains(e));
        let model_changed = self.model.as_deref() != Some(cfg.model.as_str());
        let (_, effort_opt_before) = effort_option(&self.choices);
        match &model_opt {
            Some(opt) if model_changed => {
                if self.set_option(opt, json!(cfg.model), false).await {
                    self.model = Some(cfg.model.clone());
                    // Switching models can change the agent's active thought_level; re-apply below.
                    self.effort = None;
                }
            }
            None if model_changed || (effort_opt_before.is_none() && initial_effort.is_some() && initial_effort != self.effort) => {
                let mut params = json!({ "sessionId": self.session, "modelId": cfg.model });
                if effort_opt_before.is_none() {
                    if let Some(e) = &initial_effort {
                        params["_meta"] = json!({ "reasoningEffort": e });
                    }
                }
                if self.conn.rpc.request("session/set_model", params).await.is_ok() {
                    self.model = Some(cfg.model.clone());
                    if effort_opt_before.is_none() {
                        self.effort = initial_effort.clone();
                    }
                }
            }
            _ => {}
        }
        // Re-read after switching model because `set_option` refreshes `configOptions`.
        let (effort_levels, effort_opt) = effort_option(&self.choices);
        let effort = cfg.effort.filter(|e| effort_levels.contains(e) && choice.efforts.contains(e));
        if let (Some(e), Some(opt)) = (effort, effort_opt) {
            if self.effort.as_ref() != Some(&e) && self.set_option(&opt, json!(e), false).await {
                self.effort = Some(e);
            }
        }
        if let Some((id, boolean)) = fast_option(&self.choices) {
            if self.fast != Some(cfg.fast) {
                let value = if boolean { Some(json!(cfg.fast)) } else { fast_value(&self.choices, &id, cfg.fast).map(Value::String) };
                if let Some(value) = value {
                    if self.set_option(&id, value, boolean).await {
                        self.fast = Some(cfg.fast);
                    }
                }
            }
        }
    }

    async fn set_option(&mut self, id: &str, value: Value, boolean: bool) -> bool {
        let mut params = json!({ "sessionId": self.session, "configId": id, "value": value });
        if boolean {
            params["type"] = json!("boolean");
        }
        match self.conn.rpc.request("session/set_config_option", params).await {
            Ok(v) => {
                if v["configOptions"].is_array() {
                    self.choices["configOptions"] = v["configOptions"].clone();
                }
                true
            }
            Err(_) => false,
        }
    }

    fn finish(s: &Session, reason: &str, stopping: bool) -> Result<Outcome, String> {
        match reason {
            "cancelled" => Ok(Outcome::Stopped),
            _ if stopping => Ok(Outcome::Stopped),
            "refusal" => Err("The model refused this request.".into()),
            "rate_limit" => Err("Your plan's usage limit is reached.".into()),
            "error" => Err("The agent ended the turn with an error.".into()),
            "max_tokens" => {
                s.gate.emit(AgentEvent::Notice { message: "The reply hit the model's output limit.".into() });
                Ok(Outcome::Done)
            }
            _ => Ok(Outcome::Done),
        }
    }

    pub async fn turn(&mut self, s: &Session, text: &str, images: &[Image], mut stop: watch::Receiver<u64>) -> Result<Outcome, String> {
        if !images.is_empty() && !self.images {
            return Err(format!("This version of {} cannot read images.", self.name));
        }
        self.configure(s).await;
        // ACP has no system prompt, so the instructions lead the first message.
        let text = if self.primed { text.to_string() } else { format!("{}\n\n---\n\n{text}", s.config().instructions) };
        self.primed = true;
        stop.borrow_and_update();

        let rpc = self.conn.rpc.clone();
        let mut prompt: Vec<Value> = images.iter().map(|i| json!({ "type": "image", "mimeType": i.mime, "data": i.data })).collect();
        prompt.push(json!({ "type": "text", "text": text }));
        let params = json!({ "sessionId": self.session, "prompt": prompt });
        let mut prompt = Box::pin(async move { rpc.request_for("session/prompt", params, None).await });
        let mut in_text = false;
        let mut message: Option<String> = None;
        let mut stopping: Option<tokio::time::Instant> = None;
        loop {
            let deadline = stopping.map(|t| t + Duration::from_secs(15));
            tokio::select! {
                out = &mut prompt => {
                    while let Ok(msg) = self.conn.events.try_recv() {
                        self.update(s, &msg, &mut in_text, &mut message);
                    }
                    let out = match out {
                        Ok(v) => v,
                        Err(_) if stopping.is_some() => return Ok(Outcome::Stopped),
                        Err(e) if e.contains("free tier can only be used") || e.contains("Free usage limit reached") => return Err(OPENCODE_FREE.into()),
                        Err(e) if e.contains("provider authentication required") => {
                            return Err(if self.model.as_deref().is_some_and(|m| m.starts_with("opencode/")) {
                                OPENCODE_FREE.into()
                            } else {
                                "OpenCode has no working sign-in for this model's provider. Run `opencode auth login` in a terminal, then try again.".into()
                            })
                        }
                        Err(e) => return Err(self.conn.explain(e)),
                    };
                    let u = if out["usage"].is_object() { &out["usage"] } else { &out["_meta"]["antigravity"]["turnUsage"] };
                    if u.is_object() {
                        let n = |k: &str| u[k].as_u64().unwrap_or(0);
                        s.gate.emit(AgentEvent::Usage { input: n("inputTokens"), output: n("outputTokens"), cache_read: n("cachedReadTokens"), cache_write: n("cachedWriteTokens") });
                    }
                    return Self::finish(s, out["stopReason"].as_str().unwrap_or("end_turn"), stopping.is_some());
                }
                msg = self.conn.events.recv() => match msg {
                    Some(msg) if msg["method"].as_str().is_some_and(|m| m.trim_start_matches('_') == "x.ai/session/prompt_complete")
                        && msg["params"]["sessionId"].as_str().is_none_or(|id| id == self.session) => {
                        return Self::finish(s, msg["params"]["stopReason"].as_str().unwrap_or("end_turn"), stopping.is_some());
                    }
                    Some(msg) => self.update(s, &msg, &mut in_text, &mut message),
                    None => return Err(self.conn.explain("the agent stopped".into())),
                },
                _ = stop.changed(), if stopping.is_none() => {
                    let _ = self.conn.rpc.notify("session/cancel", Some(json!({ "sessionId": self.session }))).await;
                    stopping = Some(tokio::time::Instant::now());
                }
                _ = async {
                    match deadline {
                        Some(d) => tokio::time::sleep_until(d).await,
                        None => std::future::pending().await,
                    }
                } => return Err("The agent did not stop when asked.".into()),
            }
        }
    }

    fn update(&mut self, s: &Session, msg: &Value, in_text: &mut bool, message: &mut Option<String>) {
        if msg["method"] != "session/update" || msg["params"]["sessionId"].as_str().is_some_and(|id| id != self.session) {
            return;
        }
        let u = &msg["params"]["update"];
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => {
                let Some(t) = u["content"]["text"].as_str() else { return };
                let id = u["messageId"].as_str().map(str::to_string);
                if !*in_text || (id.is_some() && id != *message) {
                    s.gate.emit(AgentEvent::TextStart);
                }
                *in_text = true;
                *message = id;
                s.gate.emit(AgentEvent::Text { text: t.to_string() });
            }
            "tool_call" | "tool_call_update" => *in_text = false,
            "usage_update" => {
                if let (Some(used), Some(size)) = (u["used"].as_u64(), u["size"].as_u64()) {
                    s.gate.emit(AgentEvent::Context { used, size });
                }
            }
            "config_option_update" => {
                if u["configOptions"].is_array() {
                    self.choices["configOptions"] = u["configOptions"].clone();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn permission_is_granted_only_for_our_tools() {
        let h = super::handler(vec!["get_stats".into()], false);
        let options = json!([
            { "optionId": "a", "kind": "allow_once" },
            { "optionId": "r", "kind": "reject_once" },
        ]);
        let pick = |call: serde_json::Value, options: &serde_json::Value| {
            h("session/request_permission", &json!({ "toolCall": call, "options": options }))["result"]["outcome"]["optionId"].clone()
        };
        assert_eq!(pick(json!({ "title": "get_stats (pobredux MCP Server)" }), &options), "a");
        assert_eq!(pick(json!({ "name": "mcp__pobredux__get_stats" }), &options), "a");
        assert_eq!(pick(json!({ "title": "mcp__pobredux__get_stats" }), &options), "a");
        assert_eq!(pick(json!({ "title": "mcp__pobredux__set_config" }), &options), "r");
        assert_eq!(pick(json!({ "title": "mcp__other__get_stats" }), &options), "r");
        assert_eq!(pick(json!({ "title": "mcp__pobredux__get_stats", "kind": "execute" }), &options), "r");
        assert_eq!(pick(json!({ "title": "rm -rf /", "kind": "execute" }), &options), "r");
        assert_eq!(pick(json!({ "title": "Run shell: rm -rf ~/dev.pobredux.desktop", "kind": "execute" }), &options), "r");
        assert_eq!(pick(json!({ "title": "Write file pobredux.txt" }), &options), "r");
        assert_eq!(pick(json!({ "title": "Write /tmp/pobredux/get_stats.txt", "kind": "edit" }), &options), "r");
        assert_eq!(pick(json!({ "title": "Write file" }), &json!([])), "reject-once");
        // Antigravity wraps MCP tool calls with `call_mcp_tool`, PascalCase ServerName/ToolName, and `kind: "execute"`.
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "title": "MCP Tool get_stats",
                    "args": { "Arguments": {}, "ServerName": "pobredux", "ToolName": "get_stats" },
                    "rawInput": { "Arguments": {}, "ServerName": "pobredux", "ToolName": "get_stats" },
                }),
                &options
            ),
            "a"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "rawInput": { "ServerName": "PoBRedux", "ToolName": "get_stats" },
                }),
                &options
            ),
            "a"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "args": { "ServerName": "pobredux", "ToolName": "get_stats" },
                }),
                &options
            ),
            "a"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "rawInput": { "ServerName": "other", "ToolName": "get_stats" },
                }),
                &options
            ),
            "r"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "rawInput": { "ServerName": "pobredux", "ToolName": "set_config" },
                }),
                &options
            ),
            "r"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "execute",
                    "args": { "ServerName": "pobredux", "ToolName": "get_stats" },
                    "rawInput": { "ServerName": "other", "ToolName": "get_stats" },
                }),
                &options
            ),
            "r"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "call_mcp_tool",
                    "kind": "edit",
                    "rawInput": { "ServerName": "pobredux", "ToolName": "get_stats" },
                }),
                &options
            ),
            "r"
        );
        assert_eq!(
            pick(
                json!({
                    "name": "run_command",
                    "kind": "execute",
                    "title": "MCP Tool get_stats",
                    "rawInput": { "ServerName": "pobredux", "ToolName": "get_stats" },
                }),
                &options
            ),
            "r"
        );
        assert_eq!(h("fs/read_text_file", &json!({}))["error"]["code"], -32601);
        assert_eq!(h("_x.ai/ask_user_question", &json!({}))["result"]["outcome"], "cancelled");
    }

    #[test]
    fn copilot_refusal_keeps_the_turn_going() {
        let h = super::handler(vec!["get_stats".into()], super::COPILOT.refuse_with_error);
        let options = json!([{ "optionId": "a", "kind": "allow_once" }, { "optionId": "r", "kind": "reject_once" }]);
        let ask = |call: serde_json::Value| h("session/request_permission", &json!({ "toolCall": call, "options": options }));
        let refused = ask(json!({ "title": "List files", "kind": "execute" }));
        assert!(refused["error"].is_object() && refused["result"].is_null());
        assert_eq!(ask(json!({ "title": "get_stats (pobredux MCP Server)" }))["result"]["outcome"]["optionId"], "a");
    }

    #[test]
    fn models_come_from_config_options_or_the_legacy_list() {
        let grouped = json!({ "configOptions": [
            { "id": "model", "category": "model", "type": "select", "options": [
                { "group": "g", "name": "G", "options": [{ "value": "m1", "name": "One" }] },
                { "group": "h", "name": "H", "options": [{ "value": "m2", "name": "Two" }, { "value": "m1", "name": "One" }] },
            ] },
            { "id": "effort", "category": "thought_level", "type": "select", "options": [{ "value": "low" }, { "value": "high" }] },
        ] });
        let (m, opt) = super::model_choices(&grouped);
        assert_eq!(m.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["m1", "m2"]);
        assert_eq!(m[0].efforts, ["low", "high"]);
        assert_eq!(opt.as_deref(), Some("model"));
        let legacy = json!({ "models": { "availableModels": [
            { "modelId": "grok-4.6", "name": "Grok 4.6", "_meta": { "reasoningEfforts": [{ "value": "low" }, { "id": "high" }] } },
        ] } });
        let (m, opt) = super::model_choices(&legacy);
        assert_eq!(m[0].id, "grok-4.6");
        assert_eq!(m[0].efforts, ["low", "high"]);
        assert!(opt.is_none());
    }

    #[test]
    fn fast_switches_are_found_as_boolean_or_select() {
        let boolean = json!({ "configOptions": [{ "id": "fast", "category": "model_config", "type": "boolean", "currentValue": false }] });
        assert_eq!(super::fast_option(&boolean), Some(("fast".to_string(), true)));
        let select = json!({ "configOptions": [{ "id": "speed", "name": "Fast mode", "type": "select", "options": [{ "value": "standard" }, { "value": "fast" }] }] });
        assert_eq!(super::fast_option(&select), Some(("speed".to_string(), false)));
        assert_eq!(super::fast_value(&select, "speed", true).as_deref(), Some("fast"));
        assert_eq!(super::fast_value(&select, "speed", false).as_deref(), Some("standard"));
        assert_eq!(super::fast_option(&json!({ "configOptions": [{ "id": "model", "category": "model" }] })), None);
    }

    #[test]
    fn opencode_accounts_are_counted() {
        let text = "┌  Credentials ~/auth.json\n│\n└  0 credentials\n\n┌  Environment\n│\n●  Anthropic ANTHROPIC_API_KEY\n│\n└  1 environment variable";
        assert_eq!(super::opencode_accounts(text), (1, vec!["Anthropic".to_string()]));
        assert_eq!(super::opencode_accounts("└  0 credentials").0, 0);
    }

    #[test]
    fn sign_in_failures_are_recognised() {
        assert!(super::auth_error("Authentication required: provider authentication required"));
        assert!(super::auth_error("Manual authorization is required but the current session is non-interactive."));
        assert!(super::auth_error("Gemini API key is missing or not configured."));
        assert!(!super::auth_error("connect ECONNREFUSED 127.0.0.1:443"));
    }

    #[test]
    fn opencode2_accounts_are_read_from_json() {
        let out = r#"[{"id":"anthropic","name":"Anthropic","connections":[{"type":"credential","label":"Claude Pro/Max"}]},{"id":"openai","name":"OpenAI","connections":[{"type":"env","name":"OPENAI_API_KEY"}]}]"#;
        assert_eq!(super::opencode2_accounts(out), Some((2, vec!["Anthropic".to_string(), "OpenAI".to_string()])));
        assert_eq!(super::opencode2_accounts("[]\n"), Some((0, vec![])));
        assert_eq!(super::opencode2_accounts("No authenticated integrations"), None);
        assert_eq!(super::major("2.0.22"), Some(2));
        assert_eq!(super::major("v1.18.34"), Some(1));
        assert_eq!(super::major("opencode 10.1"), Some(10));
    }

    #[test]
    fn antigravity_efforts_narrow_per_model_from_available_models() {
        let session = json!({
            "models": {
                "availableModels": [
                    { "modelId": "gemini-4-neon-low" },
                    { "modelId": "gemini-4-neon-xhigh" },
                    { "modelId": "claude-opus-5-5-low" },
                    { "modelId": "claude-opus-5-5-high" },
                    { "modelId": "gemini-pro-orchestrator-neon" }
                ]
            },
            "configOptions": [
                { "id": "model", "category": "model", "type": "select", "currentValue": "gemini-4-neon", "options": [
                    { "value": "gemini-4-neon", "name": "Gemini Neon" },
                    { "value": "claude-opus-5-5", "name": "Claude Opus 5.5" },
                    { "value": "gemini-pro-orchestrator-neon", "name": "Orchestrator (Neon)" }
                ] },
                { "id": "thought_level", "category": "thought_level", "type": "select", "options": [
                    { "value": "low" }, { "value": "medium" }, { "value": "high" }, { "value": "xhigh" }
                ] }
            ]
        });
        let (choices, _) = super::model_choices(&session);
        assert_eq!(choices[0].efforts, ["low", "xhigh"]);
        assert_eq!(choices[1].efforts, ["low", "high"]);
        assert!(choices[2].efforts.is_empty());
    }

    #[test]
    fn opencode_free_models_are_marked_unavailable_and_skipped_as_default() {
        let session = json!({
            "configOptions": [
                { "id": "model", "category": "model", "type": "select", "currentValue": "opencode/deepseek-v4.1-flash-free", "options": [
                    { "value": "opencode/deepseek-v4.1-flash-free", "name": "OpenCode / DeepSeek Free" },
                    { "value": "opencode/big-pickle", "name": "OpenCode / Big Pickle" },
                    { "value": "github-copilot/claude-sonnet-5.6", "name": "GitHub Copilot / Claude Sonnet 5.6" }
                ] }
            ]
        });
        let models = super::models_from_session(&super::OPENCODE, &session, true);
        assert!(models[0].unavailable && !models[0].recommended && models[0].note.is_some());
        assert!(models[1].unavailable && !models[1].recommended);
        assert!(!models[2].unavailable && models[2].recommended && models[2].note.is_none());
    }
}
