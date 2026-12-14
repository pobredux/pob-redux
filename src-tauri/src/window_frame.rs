use tauri::{AppHandle, Manager, PhysicalPosition, Runtime, WebviewWindowBuilder};

/// Our title bar draws the window buttons, except on macOS, where the system's traffic lights sit over it.
pub fn framed<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 12.0));
    builder.decorations(cfg!(target_os = "macos"))
}

/// Physical position for a window dropped at the cursor, clamped to that monitor (including negative coordinates).
pub fn cursor_physical_pos(
    app: &AppHandle,
    logical_w: f64,
    logical_h: f64,
    offset_x: f64,
    offset_y: f64,
) -> Option<PhysicalPosition<i32>> {
    let at = app.cursor_position().ok()?;
    let monitor = app.monitor_from_point(at.x, at.y).ok().flatten();
    let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
    let mut px = at.x - offset_x * scale;
    let mut py = at.y - offset_y * scale;
    if let Some(m) = monitor {
        let pos = m.position();
        let size = m.size();
        let min_x = pos.x as f64;
        let min_y = pos.y as f64;
        let max_x = (pos.x as f64 + size.width as f64 - logical_w * scale).max(min_x);
        let max_y = (pos.y as f64 + size.height as f64 - logical_h * scale).max(min_y);
        px = px.clamp(min_x, max_x);
        py = py.clamp(min_y, max_y);
    }
    Some(PhysicalPosition::new(px.round() as i32, py.round() as i32))
}

/// True when the saved logical position lands on any currently connected monitor.
pub fn on_screen(app: &AppHandle, x: f64, y: f64, pad_x: f64, pad_y: f64) -> bool {
    let Ok(monitors) = app.available_monitors() else { return false };
    let primary_scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    let (gx, gy) = (x + pad_x, y + pad_y);
    monitors.iter().any(|m| {
        let scale = m.scale_factor();
        let pos_self = m.position().to_logical::<f64>(scale);
        let size_self = m.size().to_logical::<f64>(scale);
        let in_self = gx >= pos_self.x && gx < pos_self.x + size_self.width && gy >= pos_self.y && gy < pos_self.y + size_self.height;
        if in_self {
            return true;
        }
        let pos_pri = m.position().to_logical::<f64>(primary_scale);
        let size_pri = m.size().to_logical::<f64>(primary_scale);
        gx >= pos_pri.x && gx < pos_pri.x + size_pri.width && gy >= pos_pri.y && gy < pos_pri.y + size_pri.height
    })
}
