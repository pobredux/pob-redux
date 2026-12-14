//! VoxCPM2 with a downloaded llama.cpp server, released after five idle minutes.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::tts::{self, Progress, SpeechServer};

const LLAMA_TAG: &str = "b13132";
const MODEL_BASE: &str = "https://huggingface.co/ggml-org/VoxCPM2-GGUF/resolve/7ea3060b0878d56dc14325b24daadd18de7a943c";

const MODEL_NAME: &str = "voxcpm2";
const IDLE: Duration = Duration::from_secs(5 * 60);

const VOICE_DESIGN: &str = "A calm, clear adult voice, warm and steady";
const VOICE_SEED: u32 = 7;

#[cfg(windows)]
const BIN: &str = "llama-server.exe";
#[cfg(not(windows))]
const BIN: &str = "llama-server";

struct Asset {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const MODEL: [Asset; 2] = [
    Asset { name: "VoxCPM2-Q8_0.gguf", bytes: 1_565_764_064, sha256: "b09cd3afab454f23922632fd474aa0d5d667e128e8bf36e81e77ec7e71fac64b" },
    Asset { name: "mmproj-VoxCPM2-BF16.gguf", bytes: 2_007_741_504, sha256: "2d0be367461d11e12a8544487491936a8f1d61d70d5313bb25dd50a4693be2ee" },
];

fn server_asset() -> Option<Asset> {
    let (name, bytes, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => ("llama-b13132-bin-ubuntu-vulkan-x64.tar.gz", 36_699_547, "96e875d4870a1d0607132b4447a19ef01ea1551f51c25515e97ff4fbf6ad5b2f"),
        ("linux", "aarch64") => ("llama-b13132-bin-ubuntu-vulkan-arm64.tar.gz", 29_453_160, "000aa90ee03c28ccdbec8056675185f18f23177b9e172e24b3e3ec3ae66b6758"),
        ("windows", "x86_64") => ("llama-b13132-bin-win-vulkan-x64.zip", 38_756_552, "19059082b3e4d7bc300a0283c15238fb0e3050d366195a4d1248df429b3c33fa"),
        ("windows", "aarch64") => ("llama-b13132-bin-win-vulkan-arm64.zip", 26_325_548, "10c90483f123b7406226da11a4820dce89648ac5c032a294f92209352bd9986d"),
        ("macos", "aarch64") => ("llama-b13132-bin-macos-arm64.tar.gz", 17_266_103, "32af61fb235f2cced4a291977c425926884e6f2dc59bdd72017fa8285cabe7db"),
        ("macos", "x86_64") => ("llama-b13132-bin-macos-x64.tar.gz", 12_840_545, "74bfdbd08e8443ed6773c5027c9b2b9b71a5c557da68e95fffae665fa7d7cc34"),
        _ => return None,
    };
    Some(Asset { name, bytes, sha256 })
}

#[derive(Clone)]
struct Endpoint {
    port: u16,
    api_key: String,
}

struct Running {
    _tree: crate::agent::which::Tree,
    child: tokio::process::Child,
    endpoint: Endpoint,
}

#[derive(Default)]
pub struct VoxState {
    server: tokio::sync::Mutex<Option<Running>>,
    used: Mutex<Option<Instant>>,
    watching: AtomicBool,
    download: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
}

#[derive(Serialize)]
pub struct VoxStatus {
    supported: bool,
    installed: bool,
    files: bool,
    bytes: u64,
}

fn model_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("models").join("voxcpm2"))
}

fn has(path: &Path, bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == bytes)
}

fn find(dir: &Path, name: &str, depth: u8) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        } else if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
    }
    if depth == 0 {
        return None;
    }
    dirs.into_iter().find_map(|d| find(&d, name, depth - 1))
}

fn server_bin(dir: &Path) -> Option<PathBuf> {
    let unpacked = dir.join(LLAMA_TAG);
    unpacked.join(".complete").is_file().then(|| find(&unpacked, BIN, 2)).flatten()
}

fn installed(dir: &Path) -> bool {
    MODEL.iter().all(|f| has(&dir.join(f.name), f.bytes)) && server_bin(dir).is_some()
}

#[tauri::command]
pub fn voxcpm_status(app: AppHandle) -> VoxStatus {
    let dir = model_dir(&app).unwrap_or_default();
    let server = server_asset();
    VoxStatus {
        supported: server.is_some(),
        installed: installed(&dir),
        files: std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some()),
        bytes: server.map_or(0, |s| s.bytes) + MODEL.iter().map(|f| f.bytes).sum::<u64>(),
    }
}

struct Unpacking<'a>(&'a Path);

impl Drop for Unpacking<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0);
    }
}

// Windows 10's tar also reads zip archives.
async fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(to);
    let cleanup = Unpacking(to);
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    #[cfg(windows)]
    let tar = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("tar.exe")).unwrap_or_else(|| "tar".into());
    #[cfg(not(windows))]
    let tar = PathBuf::from("tar");
    let mut cmd = tokio::process::Command::new(tar);
    crate::agent::restore_host_env(cmd.as_std_mut());
    cmd.arg("-xf").arg(archive).arg("-C").arg(to).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().await.map_err(|e| format!("Could not run tar to unpack llama.cpp: {e}"))?;
    if !out.status.success() {
        return Err(format!("Could not unpack llama.cpp: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    find(to, BIN, 2).ok_or("The llama.cpp download has no llama-server.")?;
    std::fs::write(to.join(".complete"), []).map_err(|e| e.to_string())?;
    std::mem::forget(cleanup);
    Ok(())
}

#[tauri::command]
pub async fn voxcpm_install(app: AppHandle, state: State<'_, VoxState>, on_progress: Channel<Progress>) -> Result<(), String> {
    let dir = model_dir(&app)?;
    let (cancel, mut cancelled) = tokio::sync::watch::channel(false);
    {
        let mut download = state.download.lock().unwrap();
        if download.is_some() {
            return Err("VoxCPM2 is already downloading.".into());
        }
        *download = Some(cancel);
    }
    let mut reported = u64::MAX;
    let installing = install(&dir, |done, total| {
        let pct = done * 100 / total;
        if pct != reported {
            reported = pct;
            let _ = on_progress.send(Progress { done, total });
        }
    });
    let result = tokio::select! {
        result = installing => result,
        _ = cancelled.changed() => Ok(()),
    };
    *state.download.lock().unwrap() = None;
    result
}

#[tauri::command]
pub fn voxcpm_cancel(state: State<'_, VoxState>) {
    if let Some(cancel) = state.download.lock().unwrap().as_ref() {
        let _ = cancel.send(true);
    }
}

#[cfg(target_os = "linux")]
fn linux_runtime_check() -> Result<(), String> {
    let exe_in_nix = std::env::current_exe().ok().is_some_and(|p| p.starts_with("/nix/store"));
    let loader = if cfg!(target_arch = "aarch64") {
        "/lib/ld-linux-aarch64.so.1"
    } else {
        "/lib64/ld-linux-x86-64.so.2"
    };
    if exe_in_nix || !Path::new(loader).exists() {
        return Err("VoxCPM2 downloads a prebuilt glibc llama-server binary that cannot run on NixOS without nix-ld. Enable programs.nix-ld or use Piper TTS instead.".into());
    }
    let has_vulkan = [
        "/usr/lib/libvulkan.so.1",
        "/usr/lib64/libvulkan.so.1",
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
        "/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/lib/aarch64-linux-gnu/libvulkan.so.1",
    ]
    .iter()
    .any(|p| Path::new(p).exists())
        || std::env::var("LD_LIBRARY_PATH")
            .ok()
            .is_some_and(|paths| paths.split(':').any(|d| Path::new(d).join("libvulkan.so.1").exists()));
    if !has_vulkan {
        return Err("VoxCPM2 requires the Vulkan loader (libvulkan.so.1). Install vulkan-loader / libvulkan1 before downloading the 3.6 GB model.".into());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn linux_runtime_check() -> Result<(), String> {
    Ok(())
}

async fn install(dir: &Path, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    linux_runtime_check()?;
    let server = server_asset().ok_or("llama.cpp publishes no server build for this system.")?;
    let dir = dir.to_path_buf();
    let client = tts::client()?;
    let total = server.bytes + MODEL.iter().map(|f| f.bytes).sum::<u64>();
    let mut before = 0u64;
    let mut report = |done: u64| progress(done, total);
    if server_bin(&dir).is_none() {
        let archive = dir.join(server.name);
        let url = format!("https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA_TAG}/{}", server.name);
        tts::download(&client, &url, &archive, server.bytes, server.sha256, |done| report(done)).await?;
        let unpacked = unpack(&archive, &dir.join(LLAMA_TAG)).await;
        let _ = std::fs::remove_file(&archive);
        unpacked?;
        server_bin(&dir).ok_or("The llama.cpp download has no llama-server.")?;
    }
    before += server.bytes;
    for f in &MODEL {
        let path = dir.join(f.name);
        if !has(&path, f.bytes) {
            tts::download(&client, &format!("{MODEL_BASE}/{}", f.name), &path, f.bytes, f.sha256, |done| report(before + done)).await?;
        }
        before += f.bytes;
    }
    Ok(())
}

#[tauri::command]
pub async fn voxcpm_remove(app: AppHandle, state: State<'_, VoxState>) -> Result<(), String> {
    if state.download.lock().unwrap().is_some() {
        return Err("Cancel the VoxCPM2 download before removing it.".into());
    }
    tts::tts_stop();
    if let Some(mut running) = state.server.lock().await.take() {
        let _ = running.child.kill().await;
    }
    let dir = model_dir(&app)?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

fn log_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}

async fn ensure(dir: &Path, state: &VoxState) -> Result<Endpoint, String> {
    let mut guard = state.server.lock().await;
    if let Some(running) = guard.as_mut() {
        if matches!(running.child.try_wait(), Ok(None)) {
            return Ok(running.endpoint.clone());
        }
    }
    *guard = None;
    let dir = dir.to_path_buf();
    if !installed(&dir) {
        return Err("VoxCPM2 is not downloaded. Download it under Settings > Audio > Read aloud.".into());
    }
    let bin = server_bin(&dir).ok_or("llama-server is missing.")?;
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| format!("No free local port: {e}"))?.port();
    let log = dir.join("server.log");
    let out = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let api_key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let endpoint = Endpoint { port, api_key };
    let mut cmd = tokio::process::Command::new(&bin);
    crate::agent::restore_host_env(cmd.as_std_mut());
    cmd.arg("-m")
        .arg(dir.join(MODEL[0].name))
        .arg("-mm")
        .arg(dir.join(MODEL[1].name))
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-np", "1", "-c", "2048", "--no-webui"])
        .env("LLAMA_API_KEY", &endpoint.api_key)
        .current_dir(bin.parent().unwrap_or(&dir))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(target_os = "linux")]
    {
        let parent = std::process::id() as libc::pid_t;
        // SAFETY: only async-signal-safe syscalls run between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                // Tree's Drop cannot run when the app is killed.
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() != parent {
                    return Err(std::io::Error::other("The app exited while starting llama-server."));
                }
                Ok(())
            });
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", bin.display()))?;
    let tree = crate::agent::which::Tree::attach(&child).ok_or("Could not contain the VoxCPM2 server process.")?;
    let client = reqwest::Client::builder().timeout(Duration::from_secs(2)).build().map_err(|e| e.to_string())?;
    let health = format!("http://127.0.0.1:{port}/health");
    let started = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("The VoxCPM2 server stopped ({status}):\n{}", log_tail(&log)));
        }
        if client.get(&health).bearer_auth(&endpoint.api_key).send().await.is_ok_and(|r| r.status().is_success()) {
            break;
        }
        if started.elapsed() > Duration::from_secs(180) {
            let _ = child.kill().await;
            return Err(format!("The VoxCPM2 server did not start within 3 minutes:\n{}", log_tail(&log)));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    log::info!("voxcpm: llama-server ready on port {port} in {} ms", started.elapsed().as_millis());
    *guard = Some(Running { _tree: tree, child, endpoint: endpoint.clone() });
    Ok(endpoint)
}

fn watch_idle(app: &AppHandle, state: &VoxState) {
    if state.watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let state = app.state::<VoxState>();
            let idle = state.used.lock().unwrap().is_some_and(|t| t.elapsed() > IDLE) && !tts::speaking();
            if idle {
                if let Some(mut running) = state.server.lock().await.take() {
                    let _ = running.child.kill().await;
                    log::info!("voxcpm: stopped the idle server");
                }
            }
        }
    });
}

async fn default_voice(dir: &Path, endpoint: &Endpoint, line: &str) -> Result<String, String> {
    let key: String = Sha256::digest(line.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    let path = dir.join(format!("voice-{key}.wav"));
    if !path.exists() {
        let body = serde_json::json!({ "model": MODEL_NAME, "input": format!("({VOICE_DESIGN}){line}"), "seed": VOICE_SEED, "response_format": "wav" });
        let client = reqwest::Client::builder().timeout(Duration::from_secs(180)).build().map_err(|e| e.to_string())?;
        let res = client.post(format!("http://127.0.0.1:{}/v1/audio/speech", endpoint.port)).bearer_auth(&endpoint.api_key).json(&body).send().await.map_err(|e| e.to_string())?;
        let ok = res.status().is_success();
        let bytes = res.bytes().await.map_err(|e| e.to_string())?;
        if !ok {
            return Err(format!("The VoxCPM2 server could not make the default voice: {}", String::from_utf8_lossy(&bytes)));
        }
        let part = tts::PendingFile(path.with_extension("part"));
        std::fs::write(&part.0, &bytes).map_err(|e| format!("{}: {e}", part.0.display()))?;
        std::fs::rename(&part.0, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn voxcpm_speak(app: AppHandle, state: State<'_, VoxState>, text: String, reference: Option<String>, sample: String, speed: Option<f32>) -> Result<(), String> {
    let asked = tts::generation();
    *state.used.lock().unwrap() = Some(Instant::now());
    let dir = model_dir(&app)?;
    let endpoint = ensure(&dir, &state).await?;
    watch_idle(&app, &state);
    let reference = match reference.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()) {
        Some(path) => path,
        None => default_voice(&dir, &endpoint, sample.trim()).await?,
    };
    // Stop pressed while the server was starting.
    if tts::generation() != asked {
        return Ok(());
    }
    let server = SpeechServer::local(format!("http://127.0.0.1:{}/v1/audio/speech", endpoint.port), MODEL_NAME, reference, endpoint.api_key);
    let result = tts::speak_with(text, server, speed.unwrap_or(1.0)).await;
    *state.used.lock().unwrap() = Some(Instant::now());
    result
}

pub fn shutdown(app: &AppHandle) {
    if let Ok(mut guard) = app.state::<VoxState>().server.try_lock() {
        if let Some(mut running) = guard.take() {
            let _ = running.child.start_kill();
            drop(running);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unpack_marks_only_complete_archives_and_cleans_up_failures() {
        let root = std::env::temp_dir().join(format!("voxcpm-unpack-{}", std::process::id()));
        let input = root.join("input");
        let to = root.join(LLAMA_TAG);
        let archive = root.join("server.tar");
        std::fs::create_dir_all(&input).unwrap();
        std::fs::write(input.join(BIN), b"server").unwrap();
        let mut cmd = std::process::Command::new("tar");
        crate::agent::restore_host_env(&mut cmd);
        assert!(cmd.arg("-cf").arg(&archive).arg("-C").arg(&input).arg(".").status().unwrap().success());
        unpack(&archive, &to).await.unwrap();
        assert!(server_bin(&root).is_some());
        assert!(to.join(".complete").is_file());
        std::fs::write(&archive, b"interrupted archive").unwrap();
        assert!(unpack(&archive, &to).await.is_err());
        assert!(!to.exists());
        assert!(server_bin(&root).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_build_is_pinned_to_the_tag() {
        assert!(server_asset().is_some_and(|a| a.name.starts_with(&format!("llama-{LLAMA_TAG}-")) && a.sha256.len() == 64));
        assert!(MODEL.iter().all(|f| f.sha256.len() == 64 && f.bytes > 1_000_000_000));
    }

    #[test]
    fn finds_the_server_in_a_nested_folder() {
        let root = std::env::temp_dir().join(format!("voxcpm-find-{}", std::process::id()));
        let nested = root.join(LLAMA_TAG).join(format!("llama-{LLAMA_TAG}"));
        std::fs::create_dir_all(&nested).unwrap();
        assert!(server_bin(&root).is_none());
        std::fs::write(nested.join(BIN), b"").unwrap();
        assert!(server_bin(&root).is_none());
        std::fs::write(root.join(LLAMA_TAG).join(".complete"), []).unwrap();
        assert_eq!(server_bin(&root), Some(nested.join(BIN)));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
