//! Finding the vendor CLIs the assistant drives, and starting them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `prefix` holds the script when an npm install can only run through node.
#[derive(Clone, Debug, Default)]
pub(crate) struct Launch {
    pub program: PathBuf,
    pub prefix: Vec<OsString>,
    pub env: Vec<(String, OsString)>,
    pub remove: Vec<&'static str>,
    /// A temporary folder that belongs to this launch, removed with its session.
    pub scratch: Option<PathBuf>,
}

impl Launch {
    pub fn display(&self) -> String {
        match self.prefix.first() {
            Some(script) => Path::new(script).display().to_string(),
            None => self.program.display().to_string(),
        }
    }

    pub fn command(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&self.program);
        restore_host_env(cmd.as_std_mut());
        for key in &self.remove {
            cmd.env_remove(key);
        }
        cmd.args(&self.prefix)
            .env("PATH", search_path())
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        cmd.process_group(0);
        cmd
    }

    pub async fn output(&self, args: &[&str], timeout: Duration) -> Result<(String, String, bool), String> {
        let mut cmd = self.command();
        cmd.args(args);
        let out = tokio::time::timeout(timeout, cmd.output())
            .await
            .map_err(|_| format!("{} {} did not answer within {}s", self.display(), args.join(" "), timeout.as_secs()))?
            .map_err(|e| format!("{}: {e}", self.display()))?;
        Ok((
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            out.status.success(),
        ))
    }
}

/// Ends a child's whole process tree when dropped. Agents start helpers of
/// their own (Antigravity's unpacker, npm's node wrapper) that outlive a plain kill.
pub(crate) struct Tree {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    group: i32,
}

// SAFETY: the job handle is owned by this value alone and closed once, in Drop.
#[cfg(windows)]
unsafe impl Send for Tree {}
#[cfg(windows)]
unsafe impl Sync for Tree {}

impl Tree {
    #[cfg(windows)]
    pub fn attach(child: &tokio::process::Child) -> Option<Self> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        let process = child.raw_handle()?;
        // SAFETY: plain Win32 calls on a job we create here and the live child's
        // handle; `info` outlives the call that reads it.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let limited = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0;
            if !limited || AssignProcessToJobObject(job, process.cast()) == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Self { job })
        }
    }

    #[cfg(unix)]
    pub fn attach(child: &tokio::process::Child) -> Option<Self> {
        child.id().map(|id| Self { group: id as i32 })
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closing the job we own kills every process in it; the group id
        // is the one the child was started in.
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
        #[cfg(unix)]
        unsafe {
            libc::killpg(self.group, libc::SIGKILL);
        }
    }
}

fn appimage_mount() -> Option<PathBuf> {
    std::env::var_os("APPDIR").filter(|_| cfg!(target_os = "linux")).map(PathBuf::from)
}

/// The AppImage's mount paths, wayland preload, and gpu.rs overrides must not reach child programs.
pub(crate) fn restore_host_env(cmd: &mut std::process::Command) {
    if let Some(ours) = std::env::var_os("POB_REDUX_DMABUF_OFF") {
        let ours = ours.to_string_lossy();
        let names = if ours == "1" { "WEBKIT_DISABLE_DMABUF_RENDERER" } else { ours.as_ref() };
        for name in names.split(',').filter(|n| !n.is_empty()) {
            cmd.env_remove(name);
        }
        cmd.env_remove("POB_REDUX_DMABUF_OFF");
    }
    let Some(mount) = appimage_mount() else {
        return;
    };
    let preloaded = std::env::var_os("POB_REDUX_PRELOADED").is_some();
    for (key, value) in host_env(&mount, preloaded, std::env::vars_os()) {
        match value {
            Some(v) => cmd.env(key, v),
            None => cmd.env_remove(key),
        };
    }
}

fn host_env(mount: &Path, preloaded: bool, vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, Option<OsString>)> {
    let mut out: Vec<(OsString, Option<OsString>)> =
        ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "POB_REDUX_PRELOADED"].into_iter().map(|k| (k.into(), None)).collect();
    for (key, value) in vars {
        let ours = |p: &PathBuf| {
            p.starts_with(mount)
                || (preloaded && key == "LD_PRELOAD" && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("libwayland-")))
        };
        let parts: Vec<PathBuf> = std::env::split_paths(&value).collect();
        let kept: Vec<&PathBuf> = parts.iter().filter(|p| !ours(p)).collect();
        if kept.len() < parts.len() {
            out.push((key, std::env::join_paths(kept).ok().filter(|v| !v.is_empty())));
        }
    }
    out
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, part| p.join(part))
}

/// Where installers put these CLIs when the app's own PATH does not say.
fn known_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(h) = home() {
        for rel in [".local/bin", ".bun/bin", ".volta/bin", ".claude/local", ".cargo/bin", ".grok/bin", ".kimi-code/bin", ".opencode/bin"] {
            dirs.push(under(&h, rel));
        }
    }
    if cfg!(windows) {
        if let Some(h) = home() {
            dirs.push(under(&h, "scoop/shims"));
        }
        if let Some(a) = env("APPDATA") {
            dirs.push(a.join("npm"));
        }
        if let Some(fnm) = env("FNM_DIR").or_else(|| env("APPDATA").map(|a| a.join("fnm"))) {
            dirs.push(under(&fnm, "aliases/default"));
        }
        if let Some(l) = env("LOCALAPPDATA") {
            for rel in ["pnpm", "Volta/bin", "Programs/nodejs", "Programs/OpenAI/Codex/bin", "cursor-agent", "agy/bin", "Microsoft/WinGet/Links", "Yarn/bin", "mise/shims"] {
                dirs.push(under(&l, rel));
            }
        }
        for var in ["SCOOP", "SCOOP_GLOBAL"] {
            if let Some(s) = env(var) {
                dirs.push(s.join("shims"));
            }
        }
        if let Some(n) = env("NVM_SYMLINK") {
            dirs.push(n);
        }
        if let Some(p) = env("ProgramData") {
            dirs.push(env("ChocolateyInstall").unwrap_or_else(|| p.join("chocolatey")).join("bin"));
            dirs.push(under(&p, "scoop/shims"));
        }
        if let Some(p) = env("ProgramFiles") {
            dirs.push(p.join("nodejs"));
            dirs.push(under(&p, "WinGet/Links"));
        }
    } else {
        if let Some(h) = home() {
            for rel in [".npm-global/bin", ".yarn/bin", ".local/share/pnpm", ".local/share/mise/shims", ".asdf/shims", ".nix-profile/bin", ".local/share/fnm/aliases/default/bin", "bin"] {
                dirs.push(under(&h, rel));
            }
            if cfg!(target_os = "macos") {
                dirs.push(under(&h, "Library/pnpm"));
                dirs.push(under(&h, "Library/Application Support/fnm/aliases/default/bin"));
            }
            dirs.extend(newest_nvm_bin(&env("NVM_DIR").unwrap_or_else(|| h.join(".nvm"))));
        }
        for d in ["/opt/homebrew/bin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/nix/var/nix/profiles/default/bin", "/run/current-system/sw/bin", "/snap/bin"] {
            dirs.push(PathBuf::from(d));
        }
    }
    dirs
}

/// npm's global installs live inside the node version nvm selected, which only a shell that sourced nvm knows.
fn newest_nvm_bin(nvm: &Path) -> Option<PathBuf> {
    let version = |name: &str| -> Option<(u32, u32, u32)> {
        let mut parts = name.strip_prefix('v')?.split('.').map(|p| p.parse::<u32>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    std::fs::read_dir(nvm.join("versions").join("node"))
        .ok()?
        .flatten()
        .filter_map(|e| Some((version(e.file_name().to_str()?)?, e.path().join("bin"))))
        .filter(|(_, bin)| bin.is_dir())
        .max_by_key(|(v, _)| *v)
        .map(|(_, bin)| bin)
}

/// The text a probe printed between two `marker` lines, ignoring whatever a profile printed around it.
fn between_markers<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let end = text.rfind(marker)?;
    let start = text[..end].rfind(marker)? + marker.len();
    Some(text[start..end].trim()).filter(|s| !s.is_empty())
}

fn capture(cmd: &mut std::process::Command, timeout: Duration) -> Option<String> {
    use std::io::Read;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    let text = rx.recv_timeout(timeout).ok();
    let _ = child.kill();
    let _ = child.wait();
    text
}

/// A GUI app on macOS or Linux starts with a bare PATH, so ask the login shell.
#[cfg(not(windows))]
fn login_shell_path() -> Option<OsString> {
    let fallback = if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/bash" };
    let mut shells: Vec<OsString> = std::env::var_os("SHELL").into_iter().collect();
    shells.push(fallback.into());
    shells.dedup();
    shells.iter().find_map(shell_path).or_else(launchctl_path)
}

#[cfg(not(windows))]
fn launchctl_path() -> Option<OsString> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("/bin/launchctl").args(["getenv", "PATH"]).output().ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!path.is_empty()).then(|| path.into())
}

/// `printenv` rather than `$PATH`: fish expands `$PATH` with spaces between the entries.
#[cfg(not(windows))]
fn shell_path(shell: &OsString) -> Option<OsString> {
    let mut cmd = std::process::Command::new(shell);
    restore_host_env(&mut cmd);
    cmd.args(["-ilc", "printf '\\n__PATH__\\n'; printenv PATH; printf '\\n__PATH__\\n'"]);
    let text = capture(&mut cmd, Duration::from_secs(4))?;
    between_markers(&text, "__PATH__").map(OsString::from)
}

#[cfg(windows)]
fn login_shell_path() -> Option<OsString> {
    None
}

/// fnm and mise add node to PATH only in the PowerShell profile; the registry has CLIs installed after launch.
#[cfg(windows)]
fn powershell_paths() -> Vec<PathBuf> {
    const SCRIPT: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Write-Output '__PATH__'; $env:PATH; \
        [Environment]::GetEnvironmentVariable('Path', 'User'); [Environment]::GetEnvironmentVariable('Path', 'Machine'); Write-Output '__PATH__'";
    let probes = [("powershell.exe", false), ("pwsh.exe", true), ("powershell.exe", true)];
    let outputs: Vec<Option<String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = probes
            .iter()
            .map(|&(exe, profile)| {
                scope.spawn(move || {
                    let mut cmd = std::process::Command::new(exe);
                    cmd.args(["-NoLogo", "-NonInteractive"]);
                    if !profile {
                        cmd.arg("-NoProfile");
                    }
                    cmd.args(["-Command", SCRIPT]);
                    capture(&mut cmd, Duration::from_secs(6))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    outputs.iter().flatten().filter_map(|text| between_markers(text, "__PATH__")).flat_map(split_windows_path).collect()
}

#[cfg(windows)]
fn split_windows_path(text: &str) -> Vec<PathBuf> {
    text.split([';', '\n', '\r']).map(|s| s.trim().trim_matches('"')).filter(|s| !s.is_empty()).map(PathBuf::from).collect()
}

#[cfg(not(windows))]
fn powershell_paths() -> Vec<PathBuf> {
    Vec::new()
}

/// Read when PowerShell gives nothing back; `reg` prints in the console code page, so names outside it come out garbled.
#[cfg(windows)]
fn registry_path() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    let expand = |s: &str| {
        let re = regex::Regex::new(r"%([^%]+)%").expect("valid regex");
        re.replace_all(s, |c: &regex::Captures| std::env::var(&c[1]).unwrap_or_else(|_| c[0].to_string())).into_owned()
    };
    let mut out = Vec::new();
    for key in [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"] {
        let Ok(o) = std::process::Command::new("reg").args(["query", key, "/v", "Path"]).creation_flags(0x0800_0000).output() else {
            continue;
        };
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let line = line.trim_start();
            if line.len() < 4 || !line[..4].eq_ignore_ascii_case("path") {
                continue;
            }
            let value = line[4..].trim_start().split_once(char::is_whitespace).map(|(_, v)| v.trim()).unwrap_or("");
            out.extend(value.split(';').filter(|s| !s.is_empty()).map(|s| PathBuf::from(expand(s))));
        }
    }
    out
}

#[cfg(not(windows))]
fn registry_path() -> Vec<PathBuf> {
    Vec::new()
}

static PATH: std::sync::RwLock<Option<OsString>> = std::sync::RwLock::new(None);

pub(crate) fn search_path() -> OsString {
    if let Some(p) = PATH.read().unwrap().clone() {
        return p;
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let shells = powershell_paths();
    if shells.is_empty() {
        dirs.extend(registry_path());
    }
    dirs.extend(shells);
    if let Some(shell) = login_shell_path() {
        dirs.extend(std::env::split_paths(&shell));
    }
    dirs.extend(known_dirs());
    let mount = appimage_mount();
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && mount.as_ref().is_none_or(|m| !d.starts_with(m)) && seen.insert(d.clone()));
    let joined = std::env::join_paths(dirs).unwrap_or_default();
    *PATH.write().unwrap() = Some(joined.clone());
    joined
}

/// Forget the search path so the next lookup sees CLIs installed meanwhile.
pub(crate) fn refresh_search_path() {
    *PATH.write().unwrap() = None;
}

#[cfg(windows)]
fn node() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "node.exe" } else { "node" };
    std::env::split_paths(&search_path()).map(|d| d.join(exe)).find(|p| p.is_file())
}

/// The npm package's `codex.js` only starts this binary; running it directly saves a node process.
#[cfg(windows)]
fn native_codex(script: &Path) -> Option<PathBuf> {
    let pkg = script.parent()?.parent()?;
    let (arch, triple) = if cfg!(target_arch = "aarch64") { ("arm64", "aarch64-pc-windows-msvc") } else { ("x64", "x86_64-pc-windows-msvc") };
    let platform = format!("codex-win32-{arch}");
    [pkg.join("node_modules").join("@openai").join(&platform), pkg.parent()?.join(&platform), pkg.to_path_buf()]
        .into_iter()
        .map(|root| root.join("vendor").join(triple).join("bin").join("codex.exe"))
        .find(|p| p.is_file())
}

/// Cursor's installer puts a `.cmd` beside `versions/<date>-<commit>/` holding
/// its own node.exe and index.js; the shim runs the newest through PowerShell.
#[cfg(windows)]
fn versioned_node(shim: &Path) -> Option<Launch> {
    let dir = shim.parent()?;
    let key = |name: &str| -> Option<(u32, u32, u32)> {
        let mut parts = name.split('-').next()?.split('.').map(|p| p.parse::<u32>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    let newest = std::fs::read_dir(dir.join("versions"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("node.exe").is_file() && p.join("index.js").is_file())
        .max_by_key(|p| p.file_name().and_then(|n| n.to_str()).and_then(key))?;
    Some(Launch {
        program: newest.join("node.exe"),
        prefix: vec![newest.join("index.js").into_os_string()],
        env: vec![("CURSOR_INVOKED_AS".into(), shim.file_name()?.to_os_string())],
        ..Default::default()
    })
}

/// cmd.exe cannot carry these arguments, so follow an npm, pnpm or Yarn `.cmd` shim to its target.
#[cfg(windows)]
fn follow_shim(shim: &Path) -> Option<Launch> {
    follow_shim_from(shim, 0)
}

#[cfg(windows)]
fn follow_shim_from(shim: &Path, depth: u8) -> Option<Launch> {
    let text = std::fs::read_to_string(shim).ok()?;
    let dir = shim.parent()?;
    let re = regex::Regex::new(r#"(?i)"%(?:~dp0|dp0%)\\?([^"%]+)""#).ok()?;
    for cap in re.captures_iter(&text) {
        let target: PathBuf = dir.join(&cap[1]).components().fold(PathBuf::new(), |mut p, c| {
            if c == std::path::Component::ParentDir {
                p.pop();
            } else {
                p.push(c);
            }
            p
        });
        if !target.is_file() {
            continue;
        }
        let ext = target.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("exe") => {
                if target.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("node")) || windowed(&target) {
                    continue;
                }
                return Some(Launch { program: target, ..Default::default() });
            }
            Some("cmd" | "bat") => {
                if let Some(launch) = (depth < 2).then(|| follow_shim_from(&target, depth + 1)).flatten() {
                    return Some(launch);
                }
                continue;
            }
            Some("js" | "cjs" | "mjs") => {}
            _ if node_script(&target) => {}
            _ => continue,
        }
        if let Some(exe) = native_codex(&target) {
            return Some(Launch { program: exe, ..Default::default() });
        }
        return Some(Launch { program: node()?, prefix: vec![target.into_os_string()], ..Default::default() });
    }
    None
}

/// Grok's npm bin is `bin/grok`, a node script with no extension.
#[cfg(windows)]
fn node_script(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 128];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let first = head[..n].split(|&b| b == b'\n').next().unwrap_or_default();
    first.starts_with(b"#!") && first.windows(4).any(|w| w == b"node")
}

/// A desktop app can share a CLI's name (OpenCode's is `OpenCode.exe`), and starting it opens its window.
#[cfg(windows)]
fn windowed(exe: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    const GUI_SUBSYSTEM: u16 = 2;
    let read = || -> std::io::Result<bool> {
        let mut f = std::fs::File::open(exe)?;
        let mut offset = [0u8; 4];
        f.seek(SeekFrom::Start(0x3c))?;
        f.read_exact(&mut offset)?;
        let mut header = [0u8; 94];
        f.seek(SeekFrom::Start(u32::from_le_bytes(offset).into()))?;
        f.read_exact(&mut header)?;
        Ok(header.starts_with(b"PE\0\0") && u16::from_le_bytes([header[92], header[93]]) == GUI_SUBSYSTEM)
    };
    read().unwrap_or(false)
}

#[cfg(not(windows))]
fn windowed(_: &Path) -> bool {
    false
}

pub(crate) fn find(name: &str, configured: Option<&str>) -> Option<Launch> {
    if let Some(p) = configured.map(str::trim).filter(|p| !p.is_empty()) {
        let p = PathBuf::from(p);
        #[cfg(windows)]
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")) {
            return follow_shim(&p);
        }
        return (p.is_file() && !windowed(&p)).then(|| Launch { program: p, ..Default::default() });
    }
    for dir in std::env::split_paths(&search_path()) {
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() && !windowed(&exe) {
                return Some(Launch { program: exe, ..Default::default() });
            }
            let shim = dir.join(format!("{name}.cmd"));
            if shim.is_file() {
                if let Some(l) = follow_shim(&shim).or_else(|| versioned_node(&shim)) {
                    return Some(l);
                }
            }
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let bin = dir.join(name);
            if std::fs::metadata(&bin).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
                return Some(Launch { program: bin, ..Default::default() });
            }
        }
    }
    None
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn npm_shim_resolves_to_its_script() {
        let dir = std::env::temp_dir().join(format!("pobredux-shim-{}", std::process::id()));
        let pkg = dir.join("node_modules").join("@openai").join("codex").join("bin");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("codex.js"), "").unwrap();
        let shim = dir.join("codex.cmd");
        std::fs::write(
            &shim,
            "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n",
        )
        .unwrap();
        let launch = super::follow_shim(&shim);
        let _ = std::fs::remove_dir_all(&dir);
        if super::node().is_none() {
            return;
        }
        let launch = launch.expect("shim resolves");
        assert!(launch.display().ends_with("codex.js"), "{}", launch.display());
    }

    #[test]
    fn npm_codex_prefers_the_native_binary() {
        let dir = std::env::temp_dir().join(format!("pobredux-codex-{}", std::process::id()));
        let openai = dir.join("node_modules").join("@openai");
        let script = openai.join("codex").join("bin").join("codex.js");
        let triple = if cfg!(target_arch = "aarch64") { ("arm64", "aarch64-pc-windows-msvc") } else { ("x64", "x86_64-pc-windows-msvc") };
        let exe = openai.join(format!("codex-win32-{}", triple.0)).join("vendor").join(triple.1).join("bin").join("codex.exe");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        std::fs::write(&exe, "").unwrap();
        let found = super::native_codex(&script);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.as_deref(), Some(exe.as_path()));
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pobredux-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn npm_shim_runs_an_extensionless_node_script() {
        let dir = scratch("grok");
        let bin = dir.join("node_modules").join("@xai-official").join("grok").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("grok"), "#!/usr/bin/env node\nrequire('./grok-bootstrap.js');\n").unwrap();
        let shim = dir.join("grok.cmd");
        std::fs::write(&shim, "@ECHO off\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\@xai-official\\grok\\bin\\grok\" %*\r\n").unwrap();
        let launch = super::follow_shim(&shim);
        let _ = std::fs::remove_dir_all(&dir);
        if super::node().is_none() {
            return;
        }
        let launch = launch.expect("shim resolves");
        assert!(launch.display().ends_with("grok"), "{}", launch.display());
    }

    #[test]
    fn yarn_shim_is_followed_to_the_package_shim() {
        let dir = scratch("yarn");
        let bin = dir.join("Yarn").join("bin");
        let pkg = dir.join("Yarn").join("Data").join("global").join("node_modules");
        let exe = pkg.join("opencode-ai").join("bin").join("opencode.exe");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::create_dir_all(pkg.join(".bin")).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        std::fs::write(pkg.join(".bin").join("opencode.cmd"), "@\"%~dp0\\..\\opencode-ai\\bin\\opencode.exe\"   %*\r\n").unwrap();
        std::fs::write(bin.join("opencode.cmd"), "@\"%~dp0\\..\\Data\\global\\node_modules\\.bin\\opencode.cmd\"   %*\r\n").unwrap();
        let found = super::follow_shim(&bin.join("opencode.cmd")).map(|l| l.program);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.as_deref(), Some(exe.as_path()));
    }

    #[test]
    fn a_shim_that_calls_itself_stops() {
        let dir = scratch("loop");
        let shim = dir.join("loop.cmd");
        std::fs::write(&shim, "@\"%~dp0\\loop.cmd\" %*\r\n").unwrap();
        let found = super::follow_shim(&shim);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found.is_none());
    }

    #[test]
    fn windows_path_text_splits_into_folders() {
        let text = "Loading personal profile...\r\n__PATH__\r\nC:\\a;\"C:\\b c\";\r\nC:\\d\r\n__PATH__\r\n";
        let dirs = super::split_windows_path(super::between_markers(text, "__PATH__").unwrap());
        assert_eq!(dirs, ["C:\\a", "C:\\b c", "C:\\d"].map(std::path::PathBuf::from));
    }

    #[test]
    fn powershell_reports_the_machine_path() {
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_ascii_lowercase();
        let dirs = super::powershell_paths();
        assert!(dirs.iter().any(|d| d.to_string_lossy().to_ascii_lowercase().starts_with(&system)), "{dirs:?}");
    }

    #[test]
    fn desktop_apps_are_not_taken_for_clis() {
        let system = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("System32");
        assert!(super::windowed(&system.join("notepad.exe")));
        assert!(!super::windowed(&system.join("cmd.exe")));
        assert!(!super::windowed(&std::env::current_exe().unwrap()));
    }
}

#[cfg(test)]
mod marker_tests {
    #[test]
    fn markers_skip_what_a_shell_profile_prints() {
        let text = "Welcome to fish\n\n__PATH__\n/usr/bin:/opt/homebrew/bin\n\n__PATH__\n";
        assert_eq!(super::between_markers(text, "__PATH__"), Some("/usr/bin:/opt/homebrew/bin"));
        assert_eq!(super::between_markers("__PATH__\n\n__PATH__", "__PATH__"), None);
        assert_eq!(super::between_markers("no markers", "__PATH__"), None);
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    use std::collections::HashMap;
    use std::ffi::OsString;

    #[test]
    fn appimage_paths_are_dropped_from_child_env() {
        let vars = [
            ("PATH", "/tmp/.mount_pob/usr/bin:/usr/bin"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_pob/usr/lib"),
            ("LD_PRELOAD", "/usr/lib/libwayland-client.so.0:/opt/mine.so"),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let out: HashMap<OsString, Option<OsString>> =
            super::host_env(std::path::Path::new("/tmp/.mount_pob"), true, vars.into_iter()).into_iter().collect();
        assert_eq!(out[&OsString::from("PATH")], Some("/usr/bin".into()));
        assert_eq!(out[&OsString::from("LD_LIBRARY_PATH")], None);
        assert_eq!(out[&OsString::from("LD_PRELOAD")], Some("/opt/mine.so".into()));
        assert_eq!(out[&OsString::from("APPDIR")], None);
        assert!(!out.contains_key(&OsString::from("DBUS_SESSION_BUS_ADDRESS")));
    }
}
