use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

const TRAY_ID: &str = "main";
pub const AUTOSTART_ARG: &str = "--autostart";

static ON: AtomicBool = AtomicBool::new(false);
static HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LABELS: Mutex<Option<(String, String)>> = Mutex::new(None);

#[derive(Serialize)]
pub struct TrayStatus {
    available: bool,
    tray: bool,
    autostart: bool,
}

pub fn keeps_running(app: &AppHandle) -> bool {
    ON.load(Ordering::Relaxed) && app.tray_by_id(TRAY_ID).is_some()
}

pub fn init(app: &AppHandle) {
    if !crate::game::load_settings(app).tray {
        return;
    }
    match create(app) {
        Ok(()) => {
            ON.store(true, Ordering::Relaxed);
            if std::env::args().any(|a| a == AUTOSTART_ARG) {
                hide_all(app);
            }
        }
        Err(e) => log::warn!("tray: {e}"),
    }
}

#[cfg(target_os = "linux")]
fn available() -> bool {
    // tray-icon panics instead of returning an error when no appindicator library is installed.
    ["libayatana-appindicator3.so.1", "libappindicator3.so.1", "libayatana-appindicator3.so", "libappindicator3.so"]
        .iter()
        .any(|name| {
            let Ok(name) = std::ffi::CString::new(*name) else { return false };
            let lib = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY) };
            if lib.is_null() {
                return false;
            }
            unsafe { libc::dlclose(lib) };
            true
        })
}

#[cfg(not(target_os = "linux"))]
fn available() -> bool {
    true
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let (show, quit) = LABELS.lock().unwrap().clone().unwrap_or_else(|| ("Show PoB Redux".into(), "Quit".into()));
    let show = MenuItemBuilder::with_id("show", show).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", quit).build(app)?;
    MenuBuilder::new(app).items(&[&show, &quit]).build()
}

fn create(app: &AppHandle) -> Result<(), String> {
    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }
    if !available() {
        return Err("this desktop has no system tray".into());
    }
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(&app.package_info().name)
        .menu(&menu(app).map_err(|e| e.to_string())?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map(|_| ()).map_err(|e| e.to_string())
}

pub fn hide_all(app: &AppHandle) {
    let mut hidden = HIDDEN.lock().unwrap();
    for (label, window) in app.webview_windows() {
        if window.is_visible().unwrap_or(false) && window.hide().is_ok() && !hidden.contains(&label) {
            hidden.push(label);
        }
    }
}

pub fn show(app: &AppHandle) {
    let hidden = std::mem::take(&mut *HIDDEN.lock().unwrap());
    for label in hidden.iter().filter(|l| *l != "main") {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.show();
        }
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

pub fn bring_back(app: &AppHandle) -> bool {
    if !keeps_running(app) {
        return false;
    }
    show(app);
    true
}

fn launcher(app: &AppHandle) -> Result<auto_launch::AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    let exe = app.env().appimage.map(std::path::PathBuf::from).unwrap_or(exe);
    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder.set_app_name(&app.package_info().name).set_app_path(&exe.to_string_lossy()).set_args(&[AUTOSTART_ARG]);
    #[cfg(windows)]
    builder.set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser);
    builder.build().map_err(|e| e.to_string())
}

fn status(app: &AppHandle) -> TrayStatus {
    let autostart = launcher(app).and_then(|l| l.is_enabled().map_err(|e| e.to_string())).unwrap_or(false);
    TrayStatus { available: available(), tray: keeps_running(app), autostart }
}

#[tauri::command]
pub fn tray_status(app: AppHandle) -> TrayStatus {
    status(&app)
}

#[tauri::command]
pub fn tray_set(app: AppHandle, on: bool) -> Result<TrayStatus, String> {
    if on {
        create(&app)?;
    } else {
        app.remove_tray_by_id(TRAY_ID);
    }
    ON.store(on, Ordering::Relaxed);
    let mut settings = crate::game::load_settings(&app);
    settings.tray = on;
    crate::game::save_settings(&app, &settings)?;
    Ok(status(&app))
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, on: bool) -> Result<TrayStatus, String> {
    let launcher = launcher(&app)?;
    if on { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())?;
    Ok(status(&app))
}

#[tauri::command]
pub fn tray_labels(app: AppHandle, show: String, quit: String) {
    *LABELS.lock().unwrap() = Some((show, quit));
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = menu(&app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}
