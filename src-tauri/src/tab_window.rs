//! A main-window tab torn off into its own window, labelled `tab-<view>`, a custom layout page, `tab-page-<id>`,
//! or the sidebar, `tab-sidebar`.

use serde::Deserialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const PREFIX: &str = "tab-";

/// Every tab but Builds: opening a build there changes every window.
const VIEWS: [&str; 10] = ["overview", "tree", "skills", "items", "calcs", "config", "notes", "party", "tools", "compare"];
const MIN: (f64, f64) = (480.0, 360.0);
const DEFAULT: (f64, f64) = (1100.0, 760.0);
const SIDEBAR: &str = "sidebar";
const SIDEBAR_MIN: (f64, f64) = (280.0, 360.0);
const SIDEBAR_DEFAULT: (f64, f64) = (320.0, 820.0);

/// Logical pixels, as the window last stood.
#[derive(Deserialize)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// `at_cursor` puts a new window under the pointer, where a dragged-out tab was dropped.
#[tauri::command]
pub async fn tab_window_open(app: AppHandle, view: String, bounds: Option<Bounds>, at_cursor: Option<bool>) -> Result<(), String> {
    if !VIEWS.contains(&view.as_str()) && !is_page(&view) && view != SIDEBAR && !crate::plugins::valid_id(&view) {
        return Err(format!("{view} cannot open in its own window"));
    }
    let (min, default) = if view == SIDEBAR { (SIDEBAR_MIN, SIDEBAR_DEFAULT) } else { (MIN, DEFAULT) };
    let label = format!("{PREFIX}{view}");
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let (width, height) = bounds.as_ref().map_or(default, |b| (b.width.max(min.0), b.height.max(min.1)));
    let builder = crate::window_frame::framed(WebviewWindowBuilder::new(&app, &label, WebviewUrl::default()))
        .title("PoB Redux")
        .min_inner_size(min.0, min.1)
        .inner_size(width, height)
        .background_color(tauri::window::Color(11, 11, 12, 255));
    let cursor = if at_cursor == Some(true) { cursor_logical(&app) } else { None };
    let builder = match (cursor, bounds) {
        // The pointer lands on the new window's title bar, where the tab was held.
        (Some((x, y)), _) => builder.position(x - 80.0, y - 16.0),
        (None, Some(b)) if on_screen(&app, b.x, b.y) => builder.position(b.x, b.y),
        _ => builder.center(),
    };
    let window = builder.build().map_err(|e| e.to_string())?;
    crate::webview_keys::disable_browser_keys(&window);
    Ok(())
}

#[tauri::command]
pub async fn tab_window_close(app: AppHandle, view: String) {
    if let Some(window) = app.get_webview_window(&format!("{PREFIX}{view}")) {
        let _ = window.destroy();
    }
}

#[tauri::command]
pub fn tab_window_min_size(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    if !view_of(window.label()).is_some_and(is_page) {
        return Err("only a page window takes its views' minimum size".into());
    }
    let fit = |v: f64, min: f64, max: f64| if v.is_finite() { v.clamp(min, max) } else { min };
    let min = tauri::LogicalSize::new(fit(width, MIN.0, 4000.0), fit(height, MIN.1, 3000.0));
    window.set_min_size(Some(min)).map_err(|e| e.to_string())?;
    // Windows only enforces a new minimum on the next resize, so a smaller window is grown here.
    let now = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
    if now.width < min.width || now.height < min.height {
        let grown = tauri::LogicalSize::new(now.width.max(min.width), now.height.max(min.height));
        window.set_size(grown).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn is_page(view: &str) -> bool {
    view.strip_prefix("page-").is_some_and(|id| (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

pub fn view_of(label: &str) -> Option<&str> {
    label.strip_prefix(PREFIX)
}

pub fn close_all(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if view_of(&label).is_some() {
            let _ = window.destroy();
        }
    }
}

fn cursor_logical(app: &AppHandle) -> Option<(f64, f64)> {
    let at = app.cursor_position().ok()?;
    let scale = app.monitor_from_point(at.x, at.y).ok().flatten().map_or(1.0, |m| m.scale_factor());
    Some((at.x / scale, at.y / scale))
}

/// A monitor unplugged since the window was saved would otherwise leave it out of reach.
fn on_screen(app: &AppHandle, x: f64, y: f64) -> bool {
    let Ok(monitors) = app.available_monitors() else { return false };
    monitors.iter().any(|m| {
        let scale = m.scale_factor();
        let pos = m.position().to_logical::<f64>(scale);
        let size = m.size().to_logical::<f64>(scale);
        let (gx, gy) = (x + 80.0, y + 10.0);
        gx >= pos.x && gx < pos.x + size.width && gy >= pos.y && gy < pos.y + size.height
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_ids() {
        assert!(super::is_page("page-mapping2"));
        assert!(!super::is_page("page-"));
        assert!(!super::is_page("page-Map"));
        assert!(!super::is_page("page-a/b"));
        assert!(!super::is_page("tree"));
    }
}
