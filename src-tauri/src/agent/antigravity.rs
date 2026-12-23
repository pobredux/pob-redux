//! Google Antigravity, run as the user's own `agy acp`; the standalone server older releases downloaded runs until `agy` is found.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use super::which::Launch;
use super::{AgentStatus, Cli};

const LEGACY_VERSION: &str = "agy_acp_server_1.1.1";
const LEGACY_EXE: &str = if cfg!(windows) { "agy_acp_server.exe" } else { "agy_acp_server.par" };
const LEGACY_HARNESS: &str = if cfg!(windows) { "localharness_external.exe" } else { "localharness_external" };
const MARKER: &str = ".pob-redux-signed-in";

/// Credentials and settings from the user's own Google and Gemini setup stay out of the legacy server's private profile.
const REMOVED: &[&str] = &[
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_CLOUD_PROJECT",
    "GOOGLE_CLOUD_LOCATION",
    "GOOGLE_CLOUD_QUOTA_PROJECT",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GCLOUD_PROJECT",
    "CLOUDSDK_CORE_PROJECT",
    "AGY_ACP_CCPA_PROJECT",
    "AGY_ACP_ENABLE_OAUTH",
    "GEMINI_HOME",
    "AGY_ACP_FORCE_FILE_STORAGE",
    "ANTIGRAVITY_HARNESS_PATH",
    "BROWSER",
    "PYTHONUNBUFFERED",
];

fn local(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map_err(|e| e.to_string())
}

fn legacy_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(local(app)?.join("tools").join("antigravity").join(LEGACY_VERSION))
}

fn profile(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(local(app)?.join("antigravity-profile"))
}

fn legacy_managed(app: &AppHandle) -> Option<PathBuf> {
    let dir = legacy_dir(app).ok()?;
    (dir.join(LEGACY_EXE).is_file() && dir.join(LEGACY_HARNESS).is_file()).then(|| dir.join(LEGACY_EXE))
}

pub(crate) fn is_legacy(launch: &Launch) -> bool {
    launch.program.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("agy_acp_server"))
}

pub(crate) fn launch(app: &AppHandle, configured: Option<&str>) -> Option<Launch> {
    if let Some(p) = configured.map(str::trim).filter(|p| !p.is_empty()) {
        let path = PathBuf::from(p);
        return if path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("agy_acp_server")) {
            path.is_file().then(|| legacy(app, path)).flatten()
        } else {
            super::which::find("agy", Some(p))
        };
    }
    super::which::find("agy", None).or_else(|| {
        let exe = legacy_managed(app).or_else(|| super::which::find("agy_acp_server", None).map(|l| l.program))?;
        legacy(app, exe)
    })
}

/// The legacy server unpacks about 1 GB per launch, into a short folder the app clears at startup (Windows' path limit).
fn legacy(app: &AppHandle, exe: PathBuf) -> Option<Launch> {
    let profile = profile(app).ok()?;
    let settings = profile.join("antigravity-acp");
    std::fs::create_dir_all(&settings).ok()?;
    std::fs::write(settings.join("settings.json"), "{\"auth\":{\"type\":\"oauth-personal\"}}\n").ok()?;
    let temp = local(app).ok()?.join("agent").join("t").join(super::random_hex(4).ok()?);
    std::fs::create_dir_all(&temp).ok()?;

    let mut env: Vec<(String, OsString)> = vec![
        ("GEMINI_HOME".into(), profile.into_os_string()),
        ("AGY_ACP_FORCE_FILE_STORAGE".into(), "1".into()),
        ("ANTIGRAVITY_HARNESS_PATH".into(), harness_of(&exe).into_os_string()),
        ("PYTHONUNBUFFERED".into(), "1".into()),
    ];
    if cfg!(windows) {
        env.push(("TEMP".into(), temp.clone().into_os_string()));
        env.push(("TMP".into(), temp.clone().into_os_string()));
    } else {
        env.push(("TMPDIR".into(), temp.clone().into_os_string()));
    }
    let prefix = if cfg!(target_os = "linux") { vec!["--uid=".into()] } else { Vec::new() };
    Some(Launch { program: exe, prefix, env, remove: REMOVED.to_vec(), scratch: Some(temp) })
}

fn harness_of(exe: &Path) -> PathBuf {
    exe.with_file_name(LEGACY_HARNESS)
}

/// Starting the legacy server unpacks about 1 GB, so its status comes from the files, not a probe.
pub(crate) async fn status(app: &AppHandle, launch: Option<Launch>) -> (AgentStatus, Option<Vec<crate::ai::ModelInfo>>) {
    let Some(launch) = launch else {
        return (AgentStatus::default(), None);
    };
    if !is_legacy(&launch) {
        return super::detect(Some(launch), Cli::Antigravity).await;
    }
    super::remove_launch(&launch);
    let signed_in = profile(app).is_ok_and(|p| p.join(MARKER).is_file());
    (
        AgentStatus {
            installed: true,
            path: Some(launch.program.display().to_string()),
            version: Some(LEGACY_VERSION.trim_start_matches("agy_acp_server_").to_string()),
            signed_in: Some(signed_in),
            account: signed_in.then(|| "Google account".to_string()),
            ..Default::default()
        },
        None,
    )
}

pub(crate) fn mark_signed_out(app: &AppHandle) {
    if let Ok(p) = profile(app) {
        let _ = std::fs::remove_file(p.join(MARKER));
    }
}
