//! Linux only: whether WebKitGTK draws the window on the GPU, which it reads from the environment as it starts.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::game::{self, Settings};

const DISABLE: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
#[cfg(target_os = "linux")]
const OURS: &str = "POB_REDUX_DMABUF_OFF";
#[cfg(any(target_os = "linux", test))]
const IDENTIFIER: &str = "dev.pobredux.desktop";

static FORCED: OnceLock<bool> = OnceLock::new();

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum GpuMode {
    #[default]
    Auto,
    On,
    Off,
}

impl GpuMode {
    pub fn is_auto(&self) -> bool {
        *self == GpuMode::Auto
    }

    fn draws_on_gpu(self) -> bool {
        match self {
            GpuMode::Auto => !dmabuf_breaks(),
            GpuMode::On => true,
            GpuMode::Off => false,
        }
    }
}

/// A switch to GPU drawing still unconfirmed at the next start is undone, since a black window cannot confirm it.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct GpuTrial {
    pub previous: GpuMode,
    #[serde(default)]
    pub started: bool,
}

#[derive(Serialize)]
pub struct GpuStatus {
    mode: GpuMode,
    auto_on: bool,
    active: bool,
    forced: bool,
    trial: bool,
}

// WebKitGTK's DMA-BUF path paints a black window from the AppImage's bundled WebKit and on NVIDIA's driver.
fn dmabuf_breaks() -> bool {
    std::env::var_os("APPIMAGE").is_some() || std::path::Path::new("/sys/module/nvidia").exists()
}

fn active() -> bool {
    std::env::var_os(DISABLE).is_none_or(|v| v == "0")
}

fn status(settings: &Settings) -> GpuStatus {
    let active = active();
    GpuStatus {
        mode: settings.gpu,
        auto_on: GpuMode::Auto.draws_on_gpu(),
        active,
        forced: FORCED.get().copied().unwrap_or(false),
        trial: active && settings.gpu_trial.is_some_and(|t| t.started),
    }
}

#[cfg(target_os = "linux")]
fn settings_file() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join(IDENTIFIER).join("settings.json"))
}

/// Call before Tauri starts: setting environment variables is only sound while one thread runs.
#[cfg(target_os = "linux")]
pub fn prepare() {
    // A relaunch inherits what we set, which must not read as the user's own override.
    if std::env::var_os(OURS).is_some() {
        std::env::remove_var(OURS);
        std::env::remove_var(DISABLE);
    }
    let forced = std::env::var_os("POB_REDUX_GPU").is_some() || std::env::var_os(DISABLE).is_some();
    let _ = FORCED.set(forced);
    let path = settings_file();
    let mut settings = path.as_deref().map(game::read_settings).unwrap_or_default();
    if let Some(trial) = settings.gpu_trial {
        if trial.started {
            settings.gpu = trial.previous;
            settings.gpu_trial = None;
        } else {
            settings.gpu_trial = Some(GpuTrial { started: true, ..trial });
        }
        if let Some(path) = &path {
            let _ = game::write_settings(path, &settings);
        }
    }
    if !forced && !settings.gpu.draws_on_gpu() {
        std::env::set_var(DISABLE, "1");
        std::env::set_var(OURS, "1");
    }
}

#[cfg(target_os = "linux")]
const REPORTED: &[&str] = &[
    DISABLE,
    "WEBKIT_DISABLE_COMPOSITING_MODE",
    "WEBKIT_FORCE_DMABUF_RENDERER",
    "WEBKIT_DMABUF_RENDERER_FORCE_SHM",
    "WEBKIT_SKIA_ENABLE_CPU_RENDERING",
    "POB_REDUX_GPU",
    "GDK_BACKEND",
    "GDK_SCALE",
    "GSK_RENDERER",
    "LIBGL_ALWAYS_SOFTWARE",
    "MESA_LOADER_DRIVER_OVERRIDE",
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__GLX_VENDOR_LIBRARY_NAME",
];

#[cfg(target_os = "linux")]
pub fn facts(app: &AppHandle) -> Vec<(&'static str, String)> {
    let s = status(&game::load_settings(app));
    let ours = std::env::var_os(OURS).is_some();
    let set: Vec<String> = REPORTED
        .iter()
        .filter(|name| !(ours && **name == DISABLE))
        .filter_map(|name| std::env::var(name).ok().map(|v| format!("{name}={v}")))
        .collect();
    let mode = format!("{:?}", s.mode).to_lowercase();
    let drawn = if s.active { "GPU" } else { "CPU" };
    let forced = if s.forced { ", set by the environment" } else { "" };
    vec![
        ("Window drawing", format!("{drawn} ({mode}{forced})")),
        ("Environment", if set.is_empty() { "none".into() } else { set.join(" ") }),
    ]
}

#[tauri::command]
pub fn gpu_status(app: AppHandle) -> Option<GpuStatus> {
    cfg!(target_os = "linux").then(|| status(&game::load_settings(&app)))
}

#[tauri::command]
pub fn set_gpu_mode(app: AppHandle, mode: GpuMode) -> Result<GpuStatus, String> {
    let mut settings = game::load_settings(&app);
    let previous = settings.gpu_trial.map_or(settings.gpu, |t| t.previous);
    let forced = FORCED.get().copied().unwrap_or(false);
    settings.gpu_trial = (!forced && !active() && mode.draws_on_gpu()).then_some(GpuTrial {
        previous: if previous.draws_on_gpu() { GpuMode::Off } else { previous },
        started: false,
    });
    settings.gpu = mode;
    game::save_settings(&app, &settings)?;
    Ok(status(&settings))
}

#[tauri::command]
pub fn end_gpu_trial(app: AppHandle, keep: bool) -> Result<GpuStatus, String> {
    let mut settings = game::load_settings(&app);
    if let Some(trial) = settings.gpu_trial.take() {
        if !keep {
            settings.gpu = trial.previous;
        }
    }
    game::save_settings(&app, &settings)?;
    Ok(status(&settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_config() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
    }

    #[test]
    fn settings_round_trip() {
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("gpu"));
        let s: Settings = serde_json::from_str(r#"{"game":null,"gpu":"on","gpu_trial":{"previous":"auto"}}"#).unwrap();
        assert_eq!(s.gpu, GpuMode::On);
        assert!(s.gpu_trial.is_some_and(|t| !t.started && t.previous == GpuMode::Auto));
    }
}
