use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

const ANCHOR_MAJOR: u64 = 158;
const ANCHOR_UNIX: u64 = 1_797_033_600;
// Chromium ships a major at least every four weeks, so a runtime this far behind has stopped updating.
const RELEASE_SECS: u64 = 28 * 86_400;
const STALE_MAJORS: u64 = 10;
const CRASH_LOOP: Duration = Duration::from_secs(120);
const HANG_LOG: Duration = Duration::from_secs(60);
const CRASH_FILE: &str = "webview-crash.txt";

#[derive(Clone, Serialize)]
pub struct Crash {
    reason: &'static str,
    module: Option<String>,
}

#[derive(Default)]
struct Health {
    pending: HashMap<String, Crash>,
    exits: HashMap<String, Instant>,
    hangs: HashMap<String, Instant>,
    report_dir: Option<String>,
}

static HEALTH: LazyLock<Mutex<Health>> = LazyLock::new(Mutex::default);

#[derive(Serialize)]
pub struct WebviewRuntime {
    version: String,
    old: bool,
}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("webview-health").on_webview_ready(|webview| watch(&webview)).build()
}

#[tauri::command]
pub fn take_webview_crash(window: WebviewWindow) -> Option<Crash> {
    HEALTH.lock().unwrap().pending.remove(window.label())
}

#[tauri::command]
pub fn webview_runtime() -> WebviewRuntime {
    let version = tauri::webview_version().unwrap_or_default();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    WebviewRuntime { old: cfg!(windows) && stale(&version, now), version }
}

fn stale(version: &str, now: u64) -> bool {
    let Some(major) = version.split('.').next().and_then(|m| m.parse::<u64>().ok()) else { return false };
    major + STALE_MAJORS < ANCHOR_MAJOR + now.saturating_sub(ANCHOR_UNIX) / RELEASE_SECS
}

pub fn facts<R: Runtime>(app: &AppHandle<R>) -> Vec<(&'static str, String)> {
    let last = app
        .path()
        .app_log_dir()
        .ok()
        .and_then(|dir| std::fs::read_to_string(dir.join(CRASH_FILE)).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut facts = vec![("Last webview failure", last.unwrap_or_else(|| "none".into()))];
    if cfg!(windows) {
        facts.push(("Webview up to date", if webview_runtime().old { "no".into() } else { "yes".into() }));
    }
    if let Some(dir) = HEALTH.lock().unwrap().report_dir.clone() {
        facts.push(("Webview crash reports", dir));
    }
    facts
}

// COREWEBVIEW2_PROCESS_FAILED_KIND and _REASON values; the bindings predate reasons 7 to 9.
const KIND_RENDERER: i32 = 1;
const KIND_UNRESPONSIVE: i32 = 2;
const REASON_NORMAL_EXIT: i32 = 7;

fn kind_name(kind: i32) -> &'static str {
    match kind {
        0 => "browser",
        1 => "renderer",
        2 => "unresponsive renderer",
        3 => "frame renderer",
        4 => "utility",
        5 => "sandbox helper",
        6 => "GPU",
        _ => "unknown",
    }
}

fn reason_name(reason: i32) -> &'static str {
    match reason {
        1 => "unresponsive",
        2 => "terminated",
        3 => "crashed",
        4 => "failed to launch",
        5 => "out of memory",
        7 => "exited normally",
        8 => "exited abnormally",
        9 => "blocked by code integrity",
        _ => "unexpected",
    }
}

fn exit_name(code: i32) -> String {
    let hex = format!("0x{:08X}", code as u32);
    let name = match code as u32 {
        0x8000_0003 => "STATUS_BREAKPOINT",
        0xC000_0005 => "STATUS_ACCESS_VIOLATION",
        0xC000_001D => "STATUS_ILLEGAL_INSTRUCTION",
        0xC000_0094 => "STATUS_INTEGER_DIVIDE_BY_ZERO",
        0xC000_00FD => "STATUS_STACK_OVERFLOW",
        0xC000_0374 => "STATUS_HEAP_CORRUPTION",
        0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN",
        0xC000_0428 => "STATUS_INVALID_IMAGE_HASH",
        0xE000_0008 => "out of memory",
        _ => return hex,
    };
    format!("{name} ({hex})")
}

/// True when the page should reload: a renderer that dies again within `CRASH_LOOP` keeps the error page, so it cannot loop.
#[cfg_attr(not(windows), allow(dead_code))]
fn failed<R: Runtime>(app: &AppHandle<R>, label: &str, kind: i32, reason: i32, code: i32, module: Option<String>) -> bool {
    let now = Instant::now();
    if reason == REASON_NORMAL_EXIT && kind != KIND_RENDERER {
        log::debug!("webview {label}: {} process exited normally", kind_name(kind));
        return false;
    }
    let renderer = kind == KIND_RENDERER;
    let reload = {
        let mut health = HEALTH.lock().unwrap();
        if kind == KIND_UNRESPONSIVE {
            if health.hangs.get(label).is_none_or(|t| now.duration_since(*t) >= HANG_LOG) {
                health.hangs.insert(label.to_string(), now);
                log::warn!("webview {label}: the page is not responding");
            }
            return false;
        }
        let reload = renderer && health.exits.insert(label.to_string(), now).is_none_or(|t| now.duration_since(t) > CRASH_LOOP);
        if renderer && label == "main" {
            health.pending.insert(label.to_string(), Crash { reason: reason_name(reason), module: module.clone() });
        }
        reload
    };
    let blocked = module.as_ref().map(|m| format!(", blocked {m}")).unwrap_or_default();
    let line = format!("{label} {} process {}, exit code {}{blocked}", kind_name(kind), reason_name(reason), exit_name(code));
    log::error!("webview {line}{}", if reload { "; reloading" } else { "" });
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(dir) = app.path().app_log_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(CRASH_FILE), format!("unix {at}: {line}"));
    }
    reload
}

#[cfg(windows)]
fn watch<R: Runtime>(webview: &tauri::Webview<R>) {
    let app = webview.app_handle().clone();
    let label = webview.label().to_string();
    let _ = webview.with_webview(move |platform| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::{take_pwstr, ProcessFailedEventHandler};
        use windows_core::{Interface, PWSTR};
        let Ok(core) = platform.controller().CoreWebView2() else { return };
        let mut dir = PWSTR::null();
        let found = core
            .cast::<ICoreWebView2_2>()
            .and_then(|c| c.Environment())
            .and_then(|e| e.cast::<ICoreWebView2Environment11>())
            .and_then(|e| e.FailureReportFolderPath(&mut dir));
        if found.is_ok() {
            let dir = take_pwstr(dir);
            HEALTH.lock().unwrap().report_dir.get_or_insert(dir);
        }
        let handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            args.ProcessFailedKind(&mut kind)?;
            let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
            let mut code = 0i32;
            if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                let _ = more.Reason(&mut reason);
                let _ = more.ExitCode(&mut code);
            }
            let module = args.cast::<ICoreWebView2ProcessFailedEventArgs3>().ok().and_then(|more| {
                let mut path = PWSTR::null();
                more.FailureSourceModulePath(&mut path).ok()?;
                Some(take_pwstr(path)).filter(|p| !p.is_empty())
            });
            if failed(&app, &label, kind.0, reason.0, code, module) {
                sender.Reload()?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_ProcessFailed(&handler, &mut token);
    });
}

#[cfg(not(windows))]
fn watch<R: Runtime>(_webview: &tauri::Webview<R>) {}

#[cfg(test)]
mod tests {
    use super::*;

    const YEAR: u64 = 365 * 86_400;

    #[test]
    fn runtime_staleness_follows_the_release_pace() {
        assert!(!stale("158.0.4370.61", ANCHOR_UNIX));
        assert!(!stale("150.0.1", ANCHOR_UNIX));
        assert!(stale("140.0.1", ANCHOR_UNIX));
        assert!(stale("158.0.4370.61", ANCHOR_UNIX + YEAR));
        assert!(!stale("170.0.1", ANCHOR_UNIX + YEAR));
        assert!(!stale("", ANCHOR_UNIX + 10 * YEAR));
    }

    #[test]
    fn exit_codes_are_named() {
        assert_eq!(exit_name(0x8000_0003u32 as i32), "STATUS_BREAKPOINT (0x80000003)");
        assert_eq!(exit_name(-1073740760), "STATUS_INVALID_IMAGE_HASH (0xC0000428)");
        assert_eq!(exit_name(1), "0x00000001");
    }
}
