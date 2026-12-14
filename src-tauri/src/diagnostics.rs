use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use tauri::{AppHandle, Manager, Runtime};

const LOG_NAME: &str = "pob-redux";
const LOG_TAIL_LINES: usize = 600;

pub fn log_plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};
    let level = match std::env::var("POB_REDUX_LOG").ok().as_deref() {
        Some("trace") => log::LevelFilter::Trace,
        Some("debug") => log::LevelFilter::Debug,
        Some("warn") => log::LevelFilter::Warn,
        Some("error") => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    tauri_plugin_log::Builder::new()
        .clear_targets()
        .target(Target::new(TargetKind::Stderr))
        .target(Target::new(TargetKind::LogDir { file_name: Some(LOG_NAME.into()) }))
        .rotation_strategy(RotationStrategy::KeepSome(3))
        .timezone_strategy(TimezoneStrategy::UseLocal)
        .max_file_size(4_000_000)
        .level(level)
        .level_for("pob", log::LevelFilter::Warn)
        .level_for("whisper_rs", log::LevelFilter::Warn)
        .build()
}

pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}\n{}", std::backtrace::Backtrace::force_capture());
        default_hook(info);
    }));
}

#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    let message: String = message.chars().take(4000).collect();
    match level.as_str() {
        "error" => log::error!(target: "webview", "{message}"),
        "warn" => log::warn!(target: "webview", "{message}"),
        _ => log::info!(target: "webview", "{message}"),
    }
}

#[tauri::command]
pub async fn reveal_logs(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
        let path = dir.join(format!("{LOG_NAME}.log"));
        if !path.is_file() {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            crate::browser::reveal(&app, &dir)?;
        } else {
            crate::browser::reveal(&app, &path)?;
        }
        Ok(dir.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn home_dir() -> Option<String> {
    std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok().filter(|h| h.len() > 3)
}

pub fn redact(text: &str, secrets: &[String]) -> String {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}", "$1 [masked]"),
            (r"\bsk-[A-Za-z0-9_-]{12,}", "[masked key]"),
            (r#"(?i)\b(x-api-key|authorization|api[_-]?key)(["']?\s*[:=]\s*["']?)[^\s"',&]+"#, "$1$2[masked]"),
            (r"(?i)\b(token|code|sig|secret|password|code_verifier|refresh_token|access_token)=[^&\s\x22]+", "$1=[masked]"),
        ]
        .into_iter()
        .filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r)))
        .collect()
    });
    let mut out = text.to_string();
    for secret in secrets.iter().map(|s| s.trim()).filter(|s| s.len() >= 8) {
        out = out.replace(secret, "[masked]");
    }
    if let Some(home) = home_dir() {
        for variant in [home.clone(), home.replace('\\', "/")] {
            if let Ok(re) = Regex::new(&format!("(?i){}", regex::escape(&variant))) {
                out = re.replace_all(&out, "~").into_owned();
            }
        }
    }
    for (re, with) in patterns {
        out = re.replace_all(&out, *with).into_owned();
    }
    out
}

/// The assistant log holds whole conversations, so only run metadata goes in the report.
fn assistant_summary(text: &str) -> String {
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|run| {
            let field = |k: &str| run.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let error = field("error");
            format!("{} {} {}{}", field("at"), field("provider"), field("model"), if error.is_empty() { String::new() } else { format!(" error: {error}") })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn tail(path: &Path, lines: usize) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    Some(all[all.len().saturating_sub(lines)..].join("\n"))
}

fn log_files(app: &AppHandle) -> Vec<PathBuf> {
    let mut app_logs: Vec<(std::time::SystemTime, PathBuf)> = app
        .path()
        .app_log_dir()
        .ok()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with(LOG_NAME) && name.ends_with(".log")
        })
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
        .collect();
    app_logs.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let mut files: Vec<PathBuf> = app_logs.into_iter().take(2).map(|(_, p)| p).collect();
    if let Ok(dir) = app.path().app_config_dir() {
        let assistant = dir.join("logs").join("assistant.log");
        if assistant.is_file() {
            files.push(assistant);
        }
    }
    files
}

pub fn write_report(app: &AppHandle, path: &str, facts: &[(&str, String)], secrets: &[String]) -> Result<(), String> {
    let mut out = String::from("PoB Redux diagnostics\n\n");
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    out.push_str(&format!("{:<24}{}\n", "Written (unix time)", secs));
    for (label, value) in facts {
        out.push_str(&format!("{label:<24}{value}\n"));
    }
    for file in log_files(app) {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let lines = if name == "assistant.log" { 40 } else { LOG_TAIL_LINES };
        out.push_str(&format!("\n===== {name} (last {lines} lines) =====\n"));
        let body = tail(&file, lines).map(|text| if name == "assistant.log" { assistant_summary(&text) } else { text });
        out.push_str(&body.unwrap_or_else(|| "(unreadable)".into()));
        out.push('\n');
    }
    std::fs::write(path, redact(&out, secrets)).map_err(|e| format!("{path}: {e}"))
}

#[cfg(target_os = "linux")]
fn read_trimmed(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(target_os = "linux")]
fn keyed(text: &str, key: &str, sep: char) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once(sep))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
}

#[cfg(target_os = "linux")]
fn graphics_cards() -> String {
    let mut cards: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|e| {
            let dev = e.path().join("device");
            let id = |f: &str| read_trimmed(dev.join(f)).map(|v| v.trim_start_matches("0x").to_string()).unwrap_or_else(|| "?".into());
            let driver = std::fs::read_link(dev.join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "?".into());
            let ids = format!("{}:{}", id("vendor"), id("device"));
            if ids == "?:?" { driver } else { format!("{driver} {ids}") }
        })
        .collect();
    cards.sort();
    cards.dedup();
    if let Some(version) = read_trimmed("/sys/module/nvidia/version") {
        cards.push(format!("NVIDIA driver {version}"));
    }
    if cards.is_empty() {
        "unknown".into()
    } else {
        cards.join(", ")
    }
}

#[cfg(target_os = "linux")]
fn linux_facts(facts: &mut Vec<(&'static str, String)>) {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let unknown = || String::from("unknown");
    let package = if env("APPIMAGE").is_some() {
        "AppImage"
    } else if env("FLATPAK_ID").is_some() {
        "Flatpak"
    } else {
        "system package"
    };
    let os = std::fs::read_to_string("/etc/os-release").ok().and_then(|t| keyed(&t, "PRETTY_NAME", '='));
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|t| keyed(&t, "model name", ':'));
    let memory = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| keyed(&t, "MemTotal", ':'))
        .and_then(|v| v.split_whitespace().next().and_then(|kb| kb.parse::<f64>().ok()))
        .map(|kb| format!("{:.1} GB", kb / 1_048_576.0));
    let session = format!("{} {}", env("XDG_SESSION_TYPE").unwrap_or_else(unknown), env("XDG_CURRENT_DESKTOP").unwrap_or_default());
    facts.push(("Distribution", os.unwrap_or_else(unknown)));
    facts.push(("Kernel", read_trimmed("/proc/sys/kernel/osrelease").unwrap_or_else(unknown)));
    facts.push(("Package", package.into()));
    facts.push(("Session", session.trim().to_string()));
    facts.push(("Processor", cpu.unwrap_or_else(unknown)));
    facts.push(("Memory", memory.unwrap_or_else(unknown)));
    facts.push(("Graphics cards", graphics_cards()));
}

pub fn graphics_facts(app: &AppHandle) -> Vec<(&'static str, String)> {
    let engine = if cfg!(windows) {
        "WebView2"
    } else if cfg!(target_os = "macos") {
        "WKWebView"
    } else {
        "WebKitGTK"
    };
    let facts = vec![
        ("Webview", format!("{engine} {}", tauri::webview_version().unwrap_or_else(|_| "unknown".into()))),
        ("Processor threads", std::thread::available_parallelism().map(|n| n.to_string()).unwrap_or_else(|_| "unknown".into())),
    ];
    #[cfg(target_os = "linux")]
    let facts = {
        let mut facts = facts;
        linux_facts(&mut facts);
        facts.extend(crate::gpu::facts(app));
        facts
    };
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    facts
}

#[tauri::command]
pub fn graphics_info(app: AppHandle) -> Vec<(&'static str, String)> {
    let mut facts = vec![
        ("Version", app.package_info().version.to_string()),
        ("System", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)),
    ];
    facts.extend(graphics_facts(&app));
    facts
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn masks_credentials() {
        let text = "auth: Bearer abcdef0123456789 key sk-or-v1-0123456789abcdef x-api-key: hunter2hunter2 url?token=abc123&x=1 mine=s3cr3tvalue";
        let out = redact(text, &["s3cr3tvalue".into()]);
        assert!(!out.contains("abcdef0123456789"), "{out}");
        assert!(!out.contains("sk-or-v1-0123456789abcdef"), "{out}");
        assert!(!out.contains("hunter2hunter2"), "{out}");
        assert!(!out.contains("token=abc123"), "{out}");
        assert!(!out.contains("s3cr3tvalue"), "{out}");
        assert!(out.contains("x=1"), "{out}");
    }
}
