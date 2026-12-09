//! Linux only: how WebKitGTK draws the window, which it reads from the environment as it starts.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::game::{self, Settings};

const DISABLE: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const FORCE_SHM: &str = "WEBKIT_DMABUF_RENDERER_FORCE_SHM";
const CPU_PAINT: &str = "WEBKIT_SKIA_ENABLE_CPU_RENDERING";
const VBLANK_TIMER: &str = "WEBKIT_FORCE_VBLANK_TIMER";
const GDK_BACKEND: &str = "GDK_BACKEND";
#[cfg(target_os = "linux")]
const OURS: &str = "POB_REDUX_DMABUF_OFF";
#[cfg(any(target_os = "linux", test))]
const IDENTIFIER: &str = "dev.pobredux.desktop";

type Vars = Vec<(&'static str, &'static str)>;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Start {
    forced: bool,
    wayland: bool,
    mode: GpuMode,
    options: GraphicsOptions,
    vars: Vars,
}

static START: OnceLock<Start> = OnceLock::new();

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum GpuMode {
    #[default]
    Auto,
    On,
    Shm,
    Off,
}

impl GpuMode {
    pub fn is_auto(&self) -> bool {
        *self == GpuMode::Auto
    }

    fn resolved(self) -> GpuMode {
        match self {
            GpuMode::Auto if dmabuf_breaks() => GpuMode::Off,
            GpuMode::Auto => GpuMode::On,
            mode => mode,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(default)]
pub struct GraphicsOptions {
    pub cpu_paint: bool,
    pub timer: bool,
    pub x11: bool,
}

impl GraphicsOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A graphics change still unconfirmed at the next start is undone, since a black window cannot confirm it.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct GpuTrial {
    pub previous: GpuMode,
    #[serde(default)]
    pub previous_options: GraphicsOptions,
    #[serde(default)]
    pub started: bool,
}

#[derive(Serialize)]
pub struct GpuStatus {
    mode: GpuMode,
    options: GraphicsOptions,
    auto_on: bool,
    active: bool,
    forced: bool,
    trial: bool,
    restart: bool,
    wayland: bool,
}

// WebKitGTK's DMA-BUF path paints a black window from the AppImage's bundled WebKit and on NVIDIA's driver.
fn dmabuf_breaks() -> bool {
    std::env::var_os("APPIMAGE").is_some() || std::path::Path::new("/sys/module/nvidia").exists()
}

fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v != "0")
}

fn vars(mode: GpuMode, options: GraphicsOptions, forced: bool) -> Vars {
    let mut vars = Vars::new();
    if !forced {
        match mode.resolved() {
            GpuMode::Off => vars.push((DISABLE, "1")),
            GpuMode::Shm => vars.push((FORCE_SHM, "1")),
            _ => {}
        }
    }
    if options.cpu_paint {
        vars.push((CPU_PAINT, "1"));
    }
    if options.timer {
        vars.push((VBLANK_TIMER, "1"));
    }
    if options.x11 {
        vars.push((GDK_BACKEND, "x11"));
    }
    vars
}

fn status(settings: &Settings) -> GpuStatus {
    let start = START.get();
    let forced = start.is_some_and(|s| s.forced);
    GpuStatus {
        mode: settings.gpu,
        options: settings.graphics,
        auto_on: GpuMode::Auto.resolved() == GpuMode::On,
        active: !is_set(DISABLE),
        forced,
        trial: settings.gpu_trial.is_some_and(|t| t.started),
        restart: start.is_some_and(|s| s.vars != vars(settings.gpu, settings.graphics, forced)),
        wayland: start.is_some_and(|s| s.wayland),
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
    if let Some(ours) = std::env::var_os(OURS) {
        let ours = ours.to_string_lossy().into_owned();
        // A relaunch out of an older version carries 1 here, which meant the DMA-BUF variable alone.
        for name in if ours == "1" { DISABLE } else { &ours }.split(',') {
            std::env::remove_var(name);
        }
        std::env::remove_var(OURS);
    }
    let forced = ["POB_REDUX_GPU", DISABLE, FORCE_SHM].iter().any(|name| std::env::var_os(name).is_some());
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("XDG_SESSION_TYPE").is_some_and(|v| v == "wayland");
    let path = settings_file();
    let mut settings = path.as_deref().map(game::read_settings).unwrap_or_default();
    if let Some(trial) = settings.gpu_trial {
        if trial.started {
            settings.gpu = trial.previous;
            settings.graphics = trial.previous_options;
            settings.gpu_trial = None;
        } else {
            settings.gpu_trial = Some(GpuTrial { started: true, ..trial });
        }
        if let Some(path) = &path {
            let _ = game::write_settings(path, &settings);
        }
    }
    let wanted = vars(settings.gpu, settings.graphics, forced);
    let mut set = Vec::new();
    for (name, value) in &wanted {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
            set.push(*name);
        }
    }
    if !set.is_empty() {
        std::env::set_var(OURS, set.join(","));
    }
    let _ = START.set(Start { forced, wayland, mode: settings.gpu, options: settings.graphics, vars: wanted });
}

#[cfg(target_os = "linux")]
const REPORTED: &[&str] = &[
    DISABLE,
    FORCE_SHM,
    CPU_PAINT,
    VBLANK_TIMER,
    "WEBKIT_DISABLE_COMPOSITING_MODE",
    "WEBKIT_FORCE_COMPOSITING_MODE",
    "WEBKIT_FORCE_DMABUF_RENDERER",
    "WEBKIT_DMABUF_RENDERER_DISABLE_GBM",
    "WEBKIT_SKIA_CPU_PAINTING_THREADS",
    "WEBKIT_SKIA_GPU_PAINTING_THREADS",
    "POB_REDUX_GPU",
    GDK_BACKEND,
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
    let ours = std::env::var(OURS).unwrap_or_default();
    let set: Vec<String> = REPORTED
        .iter()
        .filter(|name| !ours.split(',').any(|o| o == **name))
        .filter_map(|name| std::env::var(name).ok().map(|v| format!("{name}={v}")))
        .collect();
    let drawn = match (s.active, is_set(FORCE_SHM)) {
        (false, _) => "CPU",
        (true, true) => "GPU, frames copied",
        (true, false) => "GPU",
    };
    let forced = if s.forced { ", set by the environment" } else { "" };
    let mut chosen = vec![format!("{:?}", s.mode).to_lowercase()];
    for (on, name) in [(s.options.cpu_paint, "CPU painting"), (s.options.timer, "timer"), (s.options.x11, "XWayland")] {
        if on {
            chosen.push(name.into());
        }
    }
    let pending = if s.restart { " (restart pending)" } else { "" };
    vec![
        ("Window drawing", format!("{drawn}{forced}")),
        ("Graphics settings", format!("{}{pending}", chosen.join(", "))),
        ("Environment", if set.is_empty() { "none".into() } else { set.join(" ") }),
    ]
}

#[tauri::command]
pub fn gpu_status(app: AppHandle) -> Option<GpuStatus> {
    cfg!(target_os = "linux").then(|| status(&game::load_settings(&app)))
}

#[tauri::command]
pub fn set_graphics(app: AppHandle, mode: GpuMode, options: GraphicsOptions) -> Result<GpuStatus, String> {
    let mut settings = game::load_settings(&app);
    settings.gpu = mode;
    settings.graphics = options;
    settings.gpu_trial = START.get().and_then(|start| {
        let wanted = vars(mode, options, start.forced);
        (wanted != start.vars && wanted != [(DISABLE, "1")]).then_some(GpuTrial {
            previous: start.mode,
            previous_options: start.options,
            started: false,
        })
    });
    game::save_settings(&app, &settings)?;
    Ok(status(&settings))
}

#[tauri::command]
pub fn end_gpu_trial(app: AppHandle, keep: bool) -> Result<GpuStatus, String> {
    let mut settings = game::load_settings(&app);
    if let Some(trial) = settings.gpu_trial.take() {
        if !keep {
            settings.gpu = trial.previous;
            settings.graphics = trial.previous_options;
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
        let plain = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!plain.contains("gpu") && !plain.contains("graphics"));
        let s: Settings = serde_json::from_str(r#"{"game":null,"gpu":"on","gpu_trial":{"previous":"auto"}}"#).unwrap();
        assert_eq!(s.gpu, GpuMode::On);
        assert!(s.graphics.is_default());
        assert!(s.gpu_trial.is_some_and(|t| !t.started && t.previous == GpuMode::Auto && t.previous_options.is_default()));
        let s: Settings = serde_json::from_str(r#"{"game":null,"gpu":"shm","graphics":{"timer":true}}"#).unwrap();
        assert_eq!(s.gpu, GpuMode::Shm);
        assert_eq!(s.graphics, GraphicsOptions { timer: true, ..Default::default() });
    }

    #[test]
    fn each_choice_sets_its_own_variable() {
        let none = GraphicsOptions::default();
        assert_eq!(vars(GpuMode::On, none, false), []);
        assert_eq!(vars(GpuMode::Off, none, false), [(DISABLE, "1")]);
        assert_eq!(vars(GpuMode::Shm, none, false), [(FORCE_SHM, "1")]);
        assert_eq!(vars(GpuMode::Off, none, true), []);
        let all = GraphicsOptions { cpu_paint: true, timer: true, x11: true };
        assert_eq!(vars(GpuMode::On, all, true), [(CPU_PAINT, "1"), (VBLANK_TIMER, "1"), (GDK_BACKEND, "x11")]);
    }
}
