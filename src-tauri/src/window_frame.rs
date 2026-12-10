use tauri::{Manager, Runtime, WebviewWindowBuilder};

/// Our title bar draws the window buttons, except on macOS, where the system's traffic lights sit over it.
pub fn framed<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 12.0));
    builder.decorations(cfg!(target_os = "macos"))
}
