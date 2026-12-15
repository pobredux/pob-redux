//! Pinned always-on-top overlay windows for Overview cards (`overlay-gear`, `overlay-skills`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const PREFIX: &str = "overlay-";
const KINDS: [&str; 2] = ["gear", "skills"];
pub const DEFAULT_CLICK_THROUGH_HOTKEY: &str = "CommandOrControl+Shift+O";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayConfig {
    pub open: bool,
    pub always_on_top: bool,
    pub click_through: bool,
    pub opacity: f64,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            open: false,
            always_on_top: true,
            click_through: false,
            opacity: 0.92,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OverlayHotkeys {
    pub click_through: Option<String>,
    pub toggle_gear: Option<String>,
    pub toggle_skills: Option<String>,
}

impl Default for OverlayHotkeys {
    fn default() -> Self {
        Self {
            click_through: Some(DEFAULT_CLICK_THROUGH_HOTKEY.to_string()),
            toggle_gear: None,
            toggle_skills: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyErrors {
    pub click_through: Option<String>,
    pub toggle_gear: Option<String>,
    pub toggle_skills: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySnapshot {
    pub hotkey: Option<String>,
    pub hotkeys: OverlayHotkeys,
    pub hotkey_errors: HotkeyErrors,
    pub overlays: HashMap<String, OverlayConfig>,
}

#[derive(Deserialize)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum HotkeyAction {
    ClickThrough,
    ToggleGear,
    ToggleSkills,
}

struct Registry {
    overlays: HashMap<String, OverlayConfig>,
    hotkeys: OverlayHotkeys,
    hotkey_errors: HotkeyErrors,
    #[cfg(desktop)]
    registered: HashMap<HotkeyAction, tauri_plugin_global_shortcut::Shortcut>,
}

static STATE: LazyLock<Mutex<Registry>> = LazyLock::new(|| {
    let mut overlays = HashMap::new();
    for kind in KINDS {
        overlays.insert(kind.to_string(), OverlayConfig::default());
    }
    Mutex::new(Registry {
        overlays,
        hotkeys: OverlayHotkeys::default(),
        hotkey_errors: HotkeyErrors::default(),
        #[cfg(desktop)]
        registered: HashMap::new(),
    })
});

const WAYLAND_HOTKEY_MSG: &str = "Global hotkeys are unavailable on Wayland. Unlock overlays from the main window, or switch to XWayland in Graphics settings.";

fn is_wayland() -> bool {
    cfg!(target_os = "linux")
        && !std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11"))
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland"))
}

pub fn kind_of(label: &str) -> Option<&str> {
    let kind = label.strip_prefix(PREFIX)?;
    KINDS.contains(&kind).then_some(kind)
}

fn default_size(kind: &str) -> (f64, f64, f64, f64) {
    match kind {
        "gear" => (480.0, 410.0, 360.0, 340.0),
        _ => (440.0, 480.0, 340.0, 320.0),
    }
}

fn title_for(kind: &str) -> &'static str {
    match kind {
        "gear" => "PoB Redux — Gear Overlay",
        _ => "PoB Redux — Skills Overlay",
    }
}

fn clean_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn format_accelerator(raw: &str) -> String {
    raw.split('+')
        .map(|part| match part.trim() {
            "CommandOrControl" | "CmdOrCtrl" => {
                if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Ctrl"
                }
            }
            "Control" | "Ctrl" => "Ctrl",
            "Super" | "Command" | "Cmd" | "Meta" => {
                if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Win"
                }
            }
            "Alt" | "Option" => {
                if cfg!(target_os = "macos") {
                    "Opt"
                } else {
                    "Alt"
                }
            }
            "Shift" => "Shift",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(target_os = "windows")]
fn apply_win_opacity(window: &WebviewWindow, opacity: f64, click_through: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongW, WS_EX_LAYERED,
    };
    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = hwnd.0;
    let alpha = (opacity.clamp(0.35, 1.0) * 255.0).round() as u8;
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if alpha < 255 || click_through {
            if (ex & WS_EX_LAYERED as i32) == 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as i32);
            }
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
        } else if (ex & WS_EX_LAYERED as i32) != 0 {
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        }
    }
}

#[cfg(target_os = "macos")]
fn apply_win_opacity(window: &WebviewWindow, opacity: f64, _click_through: bool) {
    use std::ffi::{c_char, c_void};
    extern "C" {
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }
    let Ok(ns_win) = window.ns_window() else { return };
    let alpha = opacity.clamp(0.35, 1.0);
    unsafe {
        let sel = sel_registerName(c"setAlphaValue:".as_ptr());
        let send: unsafe extern "C" fn(*mut c_void, *mut c_void, f64) = std::mem::transmute(objc_msgSend as *const ());
        send(ns_win, sel, alpha);
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn apply_win_opacity(_window: &WebviewWindow, _opacity: f64, _click_through: bool) {}

fn apply_flags(window: &WebviewWindow, cfg: &OverlayConfig) {
    let _ = window.set_always_on_top(cfg.always_on_top);
    let _ = window.set_ignore_cursor_events(cfg.click_through);
    apply_win_opacity(window, cfg.opacity, cfg.click_through);
}

#[cfg(desktop)]
fn sync_hotkeys(app: &AppHandle) -> OverlaySnapshot {
    // The shortcut plugin waits for the main thread, so syncing from any other thread can deadlock with window events.
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = app.clone();
    if app.run_on_main_thread(move || drop(tx.send(sync_hotkeys_on_main(&handle)))).is_ok() {
        if let Ok(snapshot) = rx.recv() {
            return snapshot;
        }
    }
    snapshot_locked(&STATE.lock().unwrap())
}

#[cfg(desktop)]
fn sync_hotkeys_on_main(app: &AppHandle) -> OverlaySnapshot {
    use std::collections::HashSet;
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

    let (any_open, hotkeys, previous) = {
        let mut reg = STATE.lock().unwrap();
        let any_open = reg.overlays.values().any(|c| c.open);
        let hotkeys = reg.hotkeys.clone();
        let previous = std::mem::take(&mut reg.registered);
        (any_open, hotkeys, previous)
    };

    if is_wayland() {
        let mut errors = HotkeyErrors::default();
        if hotkeys.click_through.is_some() {
            errors.click_through = Some(WAYLAND_HOTKEY_MSG.to_string());
        }
        if hotkeys.toggle_gear.is_some() {
            errors.toggle_gear = Some(WAYLAND_HOTKEY_MSG.to_string());
        }
        if hotkeys.toggle_skills.is_some() {
            errors.toggle_skills = Some(WAYLAND_HOTKEY_MSG.to_string());
        }
        let mut reg = STATE.lock().unwrap();
        reg.registered.clear();
        reg.hotkey_errors = errors;
        return snapshot_locked(&reg);
    }

    let gs = app.global_shortcut();
    for shortcut in previous.into_values() {
        if gs.is_registered(shortcut) {
            let _ = gs.unregister(shortcut);
        }
    }

    let mut next_registered = HashMap::new();
    let mut errors = HotkeyErrors::default();
    let mut seen = HashSet::new();

    let specs = [
        (HotkeyAction::ClickThrough, hotkeys.click_through.as_deref(), any_open),
        (HotkeyAction::ToggleGear, hotkeys.toggle_gear.as_deref(), true),
        (HotkeyAction::ToggleSkills, hotkeys.toggle_skills.as_deref(), true),
    ];

    for (action, spec, should_register) in specs {
        let Some(raw) = spec else { continue };
        let parsed = match Shortcut::from_str(raw) {
            Ok(s) => s,
            Err(e) => {
                set_error(&mut errors, action, format!("Invalid shortcut: {e}"));
                continue;
            }
        };
        if !seen.insert(parsed) {
            set_error(&mut errors, action, "Already assigned to another overlay hotkey".to_string());
            continue;
        }
        if !should_register {
            continue;
        }
        let result = gs.on_shortcut(parsed, move |app_handle, _shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            match action {
                HotkeyAction::ClickThrough => toggle_click_through_all(app_handle),
                HotkeyAction::ToggleGear => {
                    let _ = app_handle.emit_to("main", "overlay-window:toggle", "gear");
                }
                HotkeyAction::ToggleSkills => {
                    let _ = app_handle.emit_to("main", "overlay-window:toggle", "skills");
                }
            }
        });
        match result {
            Ok(()) => {
                next_registered.insert(action, parsed);
            }
            Err(e) => {
                log::warn!("overlay hotkey ({raw}) unavailable: {e}");
                set_error(&mut errors, action, e.to_string());
            }
        }
    }

    let mut reg = STATE.lock().unwrap();
    reg.registered = next_registered;
    reg.hotkey_errors = errors;
    snapshot_locked(&reg)
}

#[cfg(not(desktop))]
fn sync_hotkeys(_app: &AppHandle) -> OverlaySnapshot {
    let reg = STATE.lock().unwrap();
    snapshot_locked(&reg)
}

fn set_error(errors: &mut HotkeyErrors, action: HotkeyAction, msg: String) {
    match action {
        HotkeyAction::ClickThrough => errors.click_through = Some(msg),
        HotkeyAction::ToggleGear => errors.toggle_gear = Some(msg),
        HotkeyAction::ToggleSkills => errors.toggle_skills = Some(msg),
    }
}

fn snapshot_locked(reg: &Registry) -> OverlaySnapshot {
    #[cfg(desktop)]
    let click_through_active = reg.registered.contains_key(&HotkeyAction::ClickThrough);
    #[cfg(not(desktop))]
    let click_through_active = false;
    OverlaySnapshot {
        hotkey: click_through_active
            .then(|| reg.hotkeys.click_through.as_deref().map(format_accelerator))
            .flatten(),
        hotkeys: reg.hotkeys.clone(),
        hotkey_errors: reg.hotkey_errors.clone(),
        overlays: reg.overlays.clone(),
    }
}

fn emit_state(app: &AppHandle, snapshot: &OverlaySnapshot) {
    let _ = app.emit("overlay-window:state", snapshot);
}

pub fn toggle_click_through_all(app: &AppHandle) {
    let (updates, snapshot) = {
        let mut reg = STATE.lock().unwrap();
        let any_locked = reg.overlays.values().any(|c| c.open && c.click_through);
        let next_locked = if is_wayland() { false } else { !any_locked };
        let mut updates = Vec::new();
        for (kind, cfg) in reg.overlays.iter_mut() {
            if cfg.open {
                cfg.click_through = next_locked;
                updates.push((kind.clone(), cfg.clone()));
            }
        }
        (updates, snapshot_locked(&reg))
    };
    for (kind, cfg) in updates {
        if let Some(window) = app.get_webview_window(&format!("{PREFIX}{kind}")) {
            apply_flags(&window, &cfg);
        }
    }
    emit_state(app, &snapshot);
}

#[tauri::command]
pub fn overlay_window_state() -> OverlaySnapshot {
    let reg = STATE.lock().unwrap();
    snapshot_locked(&reg)
}

#[tauri::command]
pub fn overlay_hotkeys_set(app: AppHandle, hotkeys: OverlayHotkeys) -> OverlaySnapshot {
    {
        let mut reg = STATE.lock().unwrap();
        reg.hotkeys = OverlayHotkeys {
            click_through: clean_opt(hotkeys.click_through),
            toggle_gear: clean_opt(hotkeys.toggle_gear),
            toggle_skills: clean_opt(hotkeys.toggle_skills),
        };
    }
    let snapshot = sync_hotkeys(&app);
    emit_state(&app, &snapshot);
    snapshot
}

#[tauri::command]
pub async fn overlay_window_open(
    app: AppHandle,
    kind: String,
    bounds: Option<Bounds>,
    at_cursor: Option<bool>,
    always_on_top: Option<bool>,
    opacity: Option<f64>,
) -> Result<OverlaySnapshot, String> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("{kind} cannot open as an overlay"));
    }
    let label = format!("{PREFIX}{kind}");
    let cfg = {
        let mut reg = STATE.lock().unwrap();
        let entry = reg.overlays.entry(kind.clone()).or_default();
        if let Some(pin) = always_on_top {
            entry.always_on_top = pin;
        }
        if let Some(op) = opacity {
            entry.opacity = op.clamp(0.35, 1.0);
        }
        entry.click_through = false;
        OverlayConfig { open: true, ..entry.clone() }
    };

    if let Some(window) = app.get_webview_window(&label) {
        {
            let mut reg = STATE.lock().unwrap();
            reg.overlays.entry(kind.clone()).or_default().open = true;
        }
        apply_flags(&window, &cfg);
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else {
        let (def_w, def_h, min_w, min_h) = default_size(&kind);
        let (width, height) = bounds.as_ref().map_or((def_w, def_h), |b| (b.width.max(min_w), b.height.max(min_h)));
        #[cfg(target_os = "linux")]
        let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::default())
            .title(title_for(&kind))
            .decorations(false)
            .transparent(true)
            .always_on_top(cfg.always_on_top)
            .min_inner_size(min_w, min_h)
            .inner_size(width, height)
            .background_color(tauri::window::Color(0, 0, 0, 0));
        #[cfg(not(target_os = "linux"))]
        let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::default())
            .title(title_for(&kind))
            .decorations(false)
            .always_on_top(cfg.always_on_top)
            .min_inner_size(min_w, min_h)
            .inner_size(width, height)
            .background_color(tauri::window::Color(11, 11, 12, 255));
        let cursor_pos = if at_cursor == Some(true) {
            crate::window_frame::cursor_physical_pos(&app, width, height, width / 2.0, 14.0)
        } else {
            None
        };
        let builder = match (cursor_pos, bounds) {
            (Some(_), _) => builder,
            (None, Some(b)) if crate::window_frame::on_screen(&app, b.x, b.y, 60.0, 10.0) => builder.position(b.x, b.y),
            _ => builder.center(),
        };
        let window = builder.build().map_err(|e| e.to_string())?;
        if let Some(pos) = cursor_pos {
            let _ = window.set_position(pos);
        }
        {
            let mut reg = STATE.lock().unwrap();
            reg.overlays.entry(kind.clone()).or_default().open = true;
        }
        crate::webview_keys::disable_browser_keys(&window);
        apply_flags(&window, &cfg);
    }

    let snapshot = sync_hotkeys(&app);
    emit_state(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn overlay_window_update(
    app: AppHandle,
    kind: String,
    always_on_top: Option<bool>,
    click_through: Option<bool>,
    opacity: Option<f64>,
) -> Result<OverlaySnapshot, String> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("unknown overlay {kind}"));
    }
    if click_through == Some(true) && is_wayland() {
        return Err("Click-through lock is disabled on Wayland because global hotkeys cannot unlock it. Switch to XWayland in Graphics settings to use click-through.".into());
    }
    let (cfg, snapshot) = {
        let mut reg = STATE.lock().unwrap();
        let entry = reg.overlays.entry(kind.clone()).or_default();
        if let Some(pin) = always_on_top {
            entry.always_on_top = pin;
        }
        if let Some(ct) = click_through {
            entry.click_through = ct;
        }
        if let Some(op) = opacity {
            entry.opacity = op.clamp(0.35, 1.0);
        }
        (entry.clone(), snapshot_locked(&reg))
    };
    if let Some(window) = app.get_webview_window(&format!("{PREFIX}{kind}")) {
        apply_flags(&window, &cfg);
    }
    emit_state(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn overlay_window_close(app: AppHandle, kind: String) {
    if let Some(window) = app.get_webview_window(&format!("{PREFIX}{kind}")) {
        let _ = window.destroy();
    }
    on_destroyed(&app, &kind);
}

pub fn on_destroyed(app: &AppHandle, kind: &str) {
    {
        let mut reg = STATE.lock().unwrap();
        if let Some(entry) = reg.overlays.get_mut(kind) {
            entry.open = false;
            entry.click_through = false;
        }
    }
    let snapshot = sync_hotkeys(app);
    emit_state(app, &snapshot);
}

pub fn close_all(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if kind_of(&label).is_some() {
            let _ = window.destroy();
        }
    }
    let previous = {
        let mut reg = STATE.lock().unwrap();
        for cfg in reg.overlays.values_mut() {
            cfg.open = false;
            cfg.click_through = false;
        }
        #[cfg(desktop)]
        {
            std::mem::take(&mut reg.registered)
        }
        #[cfg(not(desktop))]
        {
            ()
        }
    };
    #[cfg(desktop)]
    {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        let gs = app.global_shortcut();
        for shortcut in previous.into_values() {
            if gs.is_registered(shortcut) {
                let _ = gs.unregister(shortcut);
            }
        }
    }
    #[cfg(not(desktop))]
    let _ = previous;
}

#[cfg(all(test, desktop))]
mod tests {
    use super::{DEFAULT_CLICK_THROUGH_HOTKEY, format_accelerator};
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn default_and_common_accelerators_parse() {
        for accel in [
            DEFAULT_CLICK_THROUGH_HOTKEY,
            "Ctrl+Shift+G",
            "Alt+Shift+S",
            "Ctrl+Alt+1",
            "F9",
            "Ctrl+F8",
            "Shift+F10",
            "Alt+Space",
            "Ctrl+Backquote",
        ] {
            assert!(Shortcut::from_str(accel).is_ok(), "failed to parse {accel}");
        }
    }

    #[test]
    fn formats_accelerator_labels() {
        let formatted = format_accelerator(DEFAULT_CLICK_THROUGH_HOTKEY);
        assert!(formatted == "Ctrl+Shift+O" || formatted == "Cmd+Shift+O");
        assert_eq!(format_accelerator("Ctrl+Alt+G"), "Ctrl+Alt+G");
    }
}
