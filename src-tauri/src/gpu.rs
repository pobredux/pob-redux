//! Linux only: how WebKitGTK draws the window, which it reads from the environment as it starts.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::game::{self, Settings};

const DISABLE: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const FORCE_SHM: &str = "WEBKIT_DMABUF_RENDERER_FORCE_SHM";
const FORCE_DMABUF: &str = "WEBKIT_FORCE_DMABUF_RENDERER";
const NV_EXPLICIT_SYNC: &str = "__NV_DISABLE_EXPLICIT_SYNC";
const CPU_PAINT: &str = "WEBKIT_SKIA_ENABLE_CPU_RENDERING";
const VBLANK_TIMER: &str = "WEBKIT_FORCE_VBLANK_TIMER";
const SKIA_COMPOSITION: &str = "WEBKIT_USE_SKIA_FOR_COMPOSITION";
const GDK_BACKEND: &str = "GDK_BACKEND";
#[cfg(target_os = "linux")]
const OURS: &str = "POB_REDUX_DMABUF_OFF";
#[cfg(any(target_os = "linux", test))]
const IDENTIFIER: &str = "dev.pobredux.desktop";
const AUTO_RULE: u32 = 1;

type Vars = Vec<(&'static str, &'static str)>;

#[derive(Clone, Copy, Default)]
struct Host {
    forced: bool,
    wayland: bool,
    backend_x11: Option<bool>,
    nvidia: bool,
    appimage: bool,
    webkit: (u32, u32, u32),
}

impl Host {
    fn native_wayland(&self, x11: bool) -> bool {
        self.wayland && !self.backend_x11.unwrap_or(x11)
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Start {
    host: Host,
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
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(default)]
pub struct GraphicsOptions {
    pub cpu_paint: bool,
    pub timer: bool,
    pub x11: bool,
    pub legacy_compositor: bool,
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
    #[serde(default)]
    pub auto: bool,
}

#[derive(Serialize)]
pub struct GpuStatus {
    mode: GpuMode,
    options: GraphicsOptions,
    auto_on: bool,
    active: bool,
    forced: bool,
    trial: bool,
    auto_trial: bool,
    restart: bool,
    wayland: bool,
    skia_compositor: bool,
}

#[cfg(any(target_os = "linux", test))]
struct Card {
    driver: String,
    boot_vga: bool,
}

#[cfg(any(target_os = "linux", test))]
const FRAMEBUFFERS: &[&str] = &["simple-framebuffer", "simpledrm", "efi-framebuffer", "vesa-framebuffer"];

// A loaded nvidia module is not enough: hybrid laptops draw the desktop on the integrated GPU.
#[cfg(any(target_os = "linux", test))]
fn nvidia_renders(cards: &[Card], proc_nvidia: bool) -> bool {
    let gpus: Vec<&Card> = cards.iter().filter(|c| !FRAMEBUFFERS.contains(&c.driver.as_str())).collect();
    if gpus.is_empty() {
        return proc_nvidia;
    }
    match gpus.iter().find(|c| c.boot_vga) {
        Some(primary) => primary.driver == "nvidia",
        None => gpus.iter().all(|c| c.driver == "nvidia"),
    }
}

fn auto_vars(host: &Host, x11: bool) -> Vars {
    if host.nvidia {
        // Debian and Ubuntu builds of WebKit, the AppImage's included, skip the GPU on NVIDIA unless this is set.
        let mut vars = vec![(FORCE_DMABUF, "1")];
        if !host.native_wayland(x11) {
            vars.push((FORCE_SHM, "1"));
        } else if host.webkit < (2, 54, 2) {
            // WebKitGTK 2.54.2 fixed the explicit-sync crash (Error 71) on NVIDIA's Wayland driver.
            vars.push((NV_EXPLICIT_SYNC, "1"));
        }
        vars
    } else if host.appimage {
        // The AppImage's bundled WebKit has painted a black window through DMA-BUF on Mesa.
        vec![(DISABLE, "1")]
    } else {
        Vars::new()
    }
}

fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v != "0")
}

fn vars(mode: GpuMode, options: GraphicsOptions, host: &Host) -> Vars {
    let mut vars = Vars::new();
    if !host.forced {
        match mode {
            GpuMode::Auto => vars = auto_vars(host, options.x11),
            GpuMode::On => {
                if host.nvidia {
                    vars.push((FORCE_DMABUF, "1"));
                }
            }
            GpuMode::Shm => {
                if host.nvidia {
                    vars.push((FORCE_DMABUF, "1"));
                }
                vars.push((FORCE_SHM, "1"));
            }
            GpuMode::Off => vars.push((DISABLE, "1")),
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
    if options.legacy_compositor {
        vars.push((SKIA_COMPOSITION, "0"));
    }
    vars
}

/// Earlier versions turned Automatic off in the AppImage and wherever the nvidia module was loaded.
#[cfg(any(target_os = "linux", test))]
fn auto_trial(settings: &Settings, host: &Host, nvidia_module: bool) -> Option<GpuTrial> {
    if !settings.gpu.is_auto() || host.forced || settings.gpu_trial.is_some() || settings.gpu_rule >= Some(AUTO_RULE) {
        return None;
    }
    let before = if host.appimage || nvidia_module { GpuMode::Off } else { GpuMode::On };
    (vars(before, settings.graphics, host) != vars(GpuMode::Auto, settings.graphics, host)).then_some(GpuTrial {
        previous: before,
        previous_options: settings.graphics,
        started: true,
        auto: true,
    })
}

fn status(settings: &Settings) -> GpuStatus {
    let start = START.get();
    let host = start.map(|s| s.host).unwrap_or_default();
    let trial = settings.gpu_trial.filter(|t| t.started);
    GpuStatus {
        mode: settings.gpu,
        options: settings.graphics,
        auto_on: !auto_vars(&host, settings.graphics.x11).contains(&(DISABLE, "1")),
        active: !is_set(DISABLE),
        forced: host.forced,
        trial: trial.is_some(),
        auto_trial: trial.is_some_and(|t| t.auto),
        restart: start.is_some_and(|s| s.vars != vars(settings.gpu, settings.graphics, &host)),
        wayland: host.wayland,
        skia_compositor: host.webkit >= (2, 54, 0),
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

#[cfg(target_os = "linux")]
fn drm_cards() -> Vec<Card> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    dir.flatten()
        .filter(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("card")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        .filter_map(|e| {
            let device = e.path().join("device");
            let driver = std::fs::read_link(device.join("driver")).ok()?.file_name()?.to_str()?.to_owned();
            let boot_vga = std::fs::read_to_string(device.join("boot_vga")).is_ok_and(|v| v.trim() == "1");
            Some(Card { driver, boot_vga })
        })
        .collect()
}

#[cfg(target_os = "linux")]
impl Host {
    fn detect() -> Host {
        let env = |name: &str| std::env::var_os(name);
        let offload = env("__NV_PRIME_RENDER_OFFLOAD").is_some_and(|v| v == "1") || env("__GLX_VENDOR_LIBRARY_NAME").is_some_and(|v| v == "nvidia");
        let version = tauri::webview_version().unwrap_or_default();
        let mut parts = version.split('.').map(|p| p.parse().unwrap_or(0));
        Host {
            forced: ["POB_REDUX_GPU", DISABLE, FORCE_SHM].iter().any(|name| env(name).is_some()),
            wayland: env("WAYLAND_DISPLAY").is_some() || env("XDG_SESSION_TYPE").is_some_and(|v| v == "wayland"),
            backend_x11: std::env::var(GDK_BACKEND).ok().map(|b| b.starts_with("x11")),
            nvidia: offload || nvidia_renders(&drm_cards(), std::path::Path::new("/proc/driver/nvidia/version").exists()),
            appimage: env("APPIMAGE").is_some(),
            webkit: (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0)),
        }
    }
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
    let host = Host::detect();
    let path = settings_file();
    let mut settings = path.as_deref().map(game::read_settings).unwrap_or_default();
    let mut changed = false;
    if !crate::links::instance_running() {
        if let Some(trial) = settings.gpu_trial {
            if trial.started {
                settings.gpu = trial.previous;
                settings.graphics = trial.previous_options;
                settings.gpu_trial = None;
            } else {
                settings.gpu_trial = Some(GpuTrial { started: true, ..trial });
            }
            changed = true;
        }
        if let Some(trial) = auto_trial(&settings, &host, std::path::Path::new("/sys/module/nvidia").exists()) {
            settings.gpu_trial = Some(trial);
            settings.gpu_rule = Some(AUTO_RULE);
            changed = true;
        }
        if changed {
            if let Some(path) = &path {
                let _ = game::write_settings(path, &settings);
            }
        }
    }
    let wanted = vars(settings.gpu, settings.graphics, &host);
    let mut set = Vec::new();
    for (name, value) in &wanted {
        if std::env::var_os(name).is_none() || (*name == GDK_BACKEND && settings.graphics.x11) {
            std::env::set_var(name, value);
            set.push(*name);
        }
    }
    if !set.is_empty() {
        std::env::set_var(OURS, set.join(","));
    }
    let _ = START.set(Start { host, mode: settings.gpu, options: settings.graphics, vars: wanted });
}

#[cfg(target_os = "linux")]
const REPORTED: &[&str] = &[
    DISABLE,
    FORCE_SHM,
    FORCE_DMABUF,
    NV_EXPLICIT_SYNC,
    CPU_PAINT,
    VBLANK_TIMER,
    SKIA_COMPOSITION,
    "WEBKIT_DISABLE_COMPOSITING_MODE",
    "WEBKIT_FORCE_COMPOSITING_MODE",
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
    let nvidia = START.get().is_some_and(|start| start.host.nvidia);
    let mut chosen = vec![format!("{:?}", s.mode).to_lowercase()];
    if s.mode.is_auto() && nvidia {
        chosen[0].push_str(" for NVIDIA");
    }
    for (on, name) in [
        (s.options.cpu_paint, "CPU painting"),
        (s.options.timer, "timer"),
        (s.options.x11, "XWayland"),
        (s.options.legacy_compositor, "legacy compositor"),
    ] {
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
    settings.gpu_rule = Some(AUTO_RULE);
    settings.gpu_trial = START.get().and_then(|start| {
        let wanted = vars(mode, options, &start.host);
        (wanted != start.vars && wanted != [(DISABLE, "1")]).then_some(GpuTrial {
            previous: start.mode,
            previous_options: start.options,
            started: false,
            auto: false,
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

    fn card(driver: &str, boot_vga: bool) -> Card {
        Card { driver: driver.into(), boot_vga }
    }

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
        assert!(s.gpu_trial.is_some_and(|t| !t.started && !t.auto && t.previous == GpuMode::Auto && t.previous_options.is_default()));
        let s: Settings = serde_json::from_str(r#"{"game":null,"gpu":"shm","graphics":{"timer":true}}"#).unwrap();
        assert_eq!(s.gpu, GpuMode::Shm);
        assert_eq!(s.graphics, GraphicsOptions { timer: true, ..Default::default() });
        assert_eq!(s.gpu_rule, None);
    }

    #[test]
    fn each_choice_sets_its_own_variable() {
        let none = GraphicsOptions::default();
        let host = Host::default();
        assert_eq!(vars(GpuMode::On, none, &host), []);
        assert_eq!(vars(GpuMode::Auto, none, &host), []);
        assert_eq!(vars(GpuMode::Off, none, &host), [(DISABLE, "1")]);
        assert_eq!(vars(GpuMode::Shm, none, &host), [(FORCE_SHM, "1")]);
        let forced = Host { forced: true, nvidia: true, ..Host::default() };
        assert_eq!(vars(GpuMode::Off, none, &forced), []);
        assert_eq!(vars(GpuMode::Auto, none, &forced), []);
        let all = GraphicsOptions { cpu_paint: true, timer: true, x11: true, legacy_compositor: true };
        assert_eq!(
            vars(GpuMode::On, all, &forced),
            [(CPU_PAINT, "1"), (VBLANK_TIMER, "1"), (GDK_BACKEND, "x11"), (SKIA_COMPOSITION, "0")]
        );
    }

    #[test]
    fn automatic_keeps_the_gpu_on_nvidia() {
        let none = GraphicsOptions::default();
        let xwayland = GraphicsOptions { x11: true, ..none };
        let wayland = Host { wayland: true, nvidia: true, webkit: (2, 50, 4), ..Host::default() };
        assert_eq!(vars(GpuMode::Auto, none, &wayland), [(FORCE_DMABUF, "1"), (NV_EXPLICIT_SYNC, "1")]);
        assert_eq!(vars(GpuMode::Auto, none, &Host { webkit: (2, 54, 2), ..wayland }), [(FORCE_DMABUF, "1")]);
        assert_eq!(vars(GpuMode::Auto, xwayland, &wayland), [(FORCE_DMABUF, "1"), (FORCE_SHM, "1"), (GDK_BACKEND, "x11")]);
        let appimage = Host { backend_x11: Some(true), appimage: true, ..wayland };
        assert_eq!(vars(GpuMode::Auto, none, &appimage), [(FORCE_DMABUF, "1"), (FORCE_SHM, "1")]);
        let x11 = Host { nvidia: true, ..Host::default() };
        assert_eq!(vars(GpuMode::Auto, none, &x11), [(FORCE_DMABUF, "1"), (FORCE_SHM, "1")]);
        assert_eq!(vars(GpuMode::On, none, &x11), [(FORCE_DMABUF, "1")]);
        assert_eq!(vars(GpuMode::Shm, none, &x11), [(FORCE_DMABUF, "1"), (FORCE_SHM, "1")]);
        assert_eq!(vars(GpuMode::Auto, none, &Host { appimage: true, ..Host::default() }), [(DISABLE, "1")]);
    }

    #[test]
    fn nvidia_only_when_it_draws_the_desktop() {
        assert!(nvidia_renders(&[card("nvidia", true)], false));
        assert!(nvidia_renders(&[card("simple-framebuffer", false), card("nvidia", false)], false));
        assert!(!nvidia_renders(&[card("i915", true), card("nvidia", false)], true));
        assert!(!nvidia_renders(&[card("amdgpu", false), card("nvidia", false)], true));
        assert!(nvidia_renders(&[card("amdgpu", false), card("nvidia", true)], true));
        assert!(!nvidia_renders(&[card("nouveau", true)], false));
        assert!(nvidia_renders(&[], true));
        assert!(!nvidia_renders(&[card("simpledrm", true)], false));
    }

    #[test]
    fn a_changed_automatic_rule_starts_a_trial_once() {
        let nvidia = Host { nvidia: true, ..Host::default() };
        let auto = Settings::default();
        let trial = auto_trial(&auto, &nvidia, true).expect("NVIDIA moves off the CPU");
        assert!(trial.started && trial.auto && trial.previous == GpuMode::Off);
        let hybrid = Host::default();
        assert!(auto_trial(&auto, &hybrid, true).is_some_and(|t| t.previous == GpuMode::Off));
        assert!(auto_trial(&auto, &hybrid, false).is_none());
        assert!(auto_trial(&auto, &Host { appimage: true, ..hybrid }, false).is_none());
        assert!(auto_trial(&Settings { gpu_rule: Some(AUTO_RULE), ..Settings::default() }, &nvidia, true).is_none());
        assert!(auto_trial(&Settings { gpu: GpuMode::Off, ..Settings::default() }, &nvidia, true).is_none());
        assert!(auto_trial(&auto, &Host { forced: true, ..nvidia }, true).is_none());
    }
}
