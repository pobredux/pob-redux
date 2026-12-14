//! Opening web links in the user's browser.

use tauri::{AppHandle, Url};

fn web_url(url: &str) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|e| format!("not a link: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("only web links can be opened: {url}"));
    }
    Ok(parsed)
}

#[cfg(not(target_os = "linux"))]
pub fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let parsed = web_url(url)?;
    app.opener().open_url(parsed.as_str(), None::<&str>).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn reveal(app: &AppHandle, path: &std::path::Path) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if path.is_file() {
        app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
    } else {
        app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
    }
}

/// The launcher, and a browser it starts, must not inherit an AppImage's library and GTK paths.
#[cfg(target_os = "linux")]
pub fn open(_app: &AppHandle, url: &str) -> Result<(), String> {
    let parsed = web_url(url)?;
    open_host_linux(parsed.as_str())
}

#[cfg(target_os = "linux")]
pub fn reveal(_app: &AppHandle, path: &std::path::Path) -> Result<(), String> {
    let target = if path.is_file() { path.parent().unwrap_or(path) } else { path };
    open_host_linux(&target.to_string_lossy())
}

#[cfg(target_os = "linux")]
fn open_host_linux(target: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let mut last = None;
    for mut cmd in ::open::commands(target) {
        crate::agent::restore_host_env(&mut cmd);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        match cmd.spawn() {
            Ok(mut child) => {
                let launcher = cmd.get_program().to_string_lossy().into_owned();
                std::thread::spawn(move || match child.wait() {
                    Ok(status) if !status.success() => log::warn!("browser: {launcher} could not open target ({status})"),
                    Err(e) => log::warn!("browser: {launcher}: {e}"),
                    Ok(_) => {}
                });
                return Ok(());
            }
            Err(e) => last = Some(e),
        }
    }
    Err(match last {
        Some(e) => format!("no program could open the target: {e}"),
        None => "no program could open the target".into(),
    })
}

#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    open(&app, &url)
}
