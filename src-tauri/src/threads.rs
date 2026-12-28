//! Assistant threads on disk: a folder per game, with a small `<id>.meta.json` for the list beside `<id>.json`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 5 * 1024 * 1024;
const STALE_FILES: Duration = Duration::from_secs(24 * 60 * 60);

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn checked(id: &str) -> Result<&str, String> {
    if valid_id(id) {
        Ok(id)
    } else {
        Err(format!("not a thread id: {id}"))
    }
}

fn dir(app: &AppHandle, game: &str) -> Result<PathBuf, String> {
    if game != "poe1" && game != "poe2" {
        return Err(format!("unknown game {game}"));
    }
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("threads").join(game);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if crate::art::write_atomic(path, text.as_bytes()) {
        Ok(())
    } else {
        Err(format!("could not write {}", path.display()))
    }
}

fn files_dir(app: &AppHandle, game: &str, id: &str) -> Result<PathBuf, String> {
    Ok(dir(app, game)?.join(format!("{}.files", checked(id)?)))
}

fn stored_name(name: &str, unique: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') { c } else { '_' }).collect();
    let tail = &clean[clean.len().saturating_sub(80)..];
    format!("{unique}-{}", tail.trim_matches('.').replace("..", "_"))
}

fn checked_file(file: &str) -> Result<&str, String> {
    let ok = !file.is_empty() && !file.contains("..") && file.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok { Ok(file) } else { Err(format!("not an attached file: {file}")) }
}

fn is_image(name: &str) -> bool {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "avif")
}

fn check_text(name: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(format!("{name} is too large. Text files can be up to 5 MB."));
    }
    if std::str::from_utf8(bytes).is_err() || bytes.contains(&0) {
        return Err(format!("{name} is not an image or a text file."));
    }
    Ok(())
}

fn read_outside(path: &Path) -> Result<Opened, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("no file name")?;
    if crate::local_folders::is_secret_file(path) {
        return Err(format!("{name} looks like a password or key file, so it was not attached."));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("{name}: {e}"))?;
    if !file.metadata().map_err(|e| format!("{name}: {e}"))?.is_file() {
        return Err(format!("{name} is not a file."));
    }
    let image = is_image(&name);
    let limit = if image { MAX_IMAGE_BYTES } else { MAX_TEXT_BYTES };
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
    if image && bytes.len() as u64 > limit {
        return Err(format!("{name} is too large. Images can be up to 25 MB."));
    }
    if !image {
        check_text(&name, &bytes)?;
    }
    Ok(Opened { name, image, data: STANDARD.encode(bytes) })
}

/// Files attached in threads that were never sent have no list entry to delete them with.
fn sweep(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".files") else { continue };
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > STALE_FILES);
        if old && valid_id(id) && !dir.join(format!("{id}.meta.json")).exists() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// True for a file attached to a thread, the only files the assistant may read outside the allowed folders.
pub(crate) fn is_attached(app: &AppHandle, path: &Path) -> bool {
    let Ok(base) = app.path().app_local_data_dir().map(|d| d.join("threads")) else { return false };
    attached_in(&base, path)
}

fn attached_in(base: &Path, path: &Path) -> bool {
    let (Ok(base), Ok(path)) = (std::fs::canonicalize(base), std::fs::canonicalize(path)) else { return false };
    let Ok(rest) = path.strip_prefix(&base) else { return false };
    let parts: Vec<String> = rest.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    path.is_file() && parts.len() == 3 && parts[1].ends_with(".files")
}

#[derive(Serialize)]
pub struct Opened {
    name: String,
    image: bool,
    data: String,
}

#[derive(Serialize)]
pub struct Stored {
    file: String,
    path: String,
    size: usize,
}

#[derive(Deserialize, Clone)]
pub struct ImageRef {
    game: String,
    thread: String,
    file: String,
    mime: String,
}

pub(crate) struct Image {
    pub mime: String,
    pub data: String,
}

pub(crate) fn load_images(app: &AppHandle, refs: &[ImageRef]) -> Result<Vec<Image>, String> {
    refs.iter()
        .map(|r| {
            let path = files_dir(app, &r.game, &r.thread)?.join(checked_file(&r.file)?);
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(Image { mime: r.mime.clone(), data: STANDARD.encode(bytes) })
        })
        .collect()
}

/// Read a file the user picked or dropped, before it is attached.
#[tauri::command]
pub async fn attachment_open(path: String) -> Result<Opened, String> {
    tauri::async_runtime::spawn_blocking(move || read_outside(Path::new(&path))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn attachment_add(app: AppHandle, game: String, id: String, name: String, image: bool, data: String) -> Result<Stored, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = STANDARD.decode(data).map_err(|e| e.to_string())?;
        if crate::local_folders::is_secret_file(Path::new(&name)) {
            return Err(format!("{name} looks like a password or key file, so it was not attached."));
        }
        if !image {
            check_text(&name, &bytes)?;
        } else if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(format!("{name} is too large. Images can be up to 25 MB."));
        }
        let dir = files_dir(&app, &game, &id)?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = stored_name(&name, &crate::agent::random_hex(8)?);
        let path = dir.join(checked_file(&file)?);
        if !crate::art::write_atomic(&path, &bytes) {
            return Err(format!("could not write {}", path.display()));
        }
        Ok(Stored { file, path: path.to_string_lossy().into_owned(), size: bytes.len() })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn attachment_read(app: AppHandle, game: String, id: String, file: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = files_dir(&app, &game, &id)?.join(checked_file(&file)?);
        std::fs::read(&path).map(|b| STANDARD.encode(b)).map_err(|e| format!("{}: {e}", path.display()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn attachment_remove(app: AppHandle, game: String, id: String, file: String) -> Result<(), String> {
    let path = files_dir(&app, &game, &id)?.join(checked_file(&file)?);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not delete {}: {e}", path.display())),
        _ => Ok(()),
    }
}

#[tauri::command]
pub async fn threads_list(app: AppHandle, game: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = dir(&app, &game)?;
        sweep(&dir);
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
            if entry.file_name().to_string_lossy().ends_with(".meta.json") {
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    out.push(text);
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn thread_load(app: AppHandle, game: String, id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = dir(&app, &game)?.join(format!("{}.json", checked(&id)?));
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `data` is left alone when absent, so a rename or pin rewrites only the list entry.
#[tauri::command]
pub async fn thread_save(app: AppHandle, game: String, id: String, meta: String, data: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = dir(&app, &game)?;
        let id = checked(&id)?;
        if let Some(data) = data {
            write(&dir.join(format!("{id}.json")), &data)?;
        }
        write(&dir.join(format!("{id}.meta.json")), &meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn thread_delete(app: AppHandle, game: String, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = dir(&app, &game)?;
        let id = checked(&id)?;
        for suffix in [".meta.json", ".json"] {
            let path = dir.join(format!("{id}{suffix}"));
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("could not delete {}: {e}", path.display())),
            }
        }
        match std::fs::remove_dir_all(dir.join(format!("{id}.files"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("could not delete the attached files: {e}")),
            _ => {}
        }
        if let Ok(base) = app.path().app_local_data_dir() {
            crate::agent::remove_later(base.join("agent").join(format!("t-{id}")));
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_names_stay_inside_the_folder() {
        for name in ["../../x.png", "a b.png", "...", "Ünïcode file.txt", "C:\\x\\y.xml", &"a".repeat(300)] {
            let file = stored_name(name, "ab12");
            assert!(checked_file(&file).is_ok(), "{name} -> {file}");
        }
        assert!(stored_name("My Build.xml", "ab12").ends_with(".xml"));
        for bad in ["", "..", "a/b", "a\\b", "x..y"] {
            assert!(checked_file(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_attached_files_are_readable() {
        let base = std::env::temp_dir().join(format!("pob-redux-attached-{}", std::process::id()));
        let files = base.join("threads").join("poe2").join("t1.files");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("a.txt"), "hello").unwrap();
        std::fs::write(base.join("threads").join("poe2").join("t1.json"), "{}").unwrap();
        std::fs::write(base.join("outside.txt"), "no").unwrap();
        let root = base.join("threads");
        assert!(attached_in(&root, &files.join("a.txt")));
        assert!(!attached_in(&root, &files));
        assert!(!attached_in(&root, &root.join("poe2").join("t1.json")));
        assert!(!attached_in(&root, &files.join("..").join("t1.json")));
        assert!(!attached_in(&root, &base.join("outside.txt")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn opening_refuses_binary_and_key_files() {
        let base = std::env::temp_dir().join(format!("pob-redux-open-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        for (name, body, ok) in [("n.txt", &b"hi"[..], true), ("b.zip", &b"PK\0\x01"[..], false), (".env", &b"K=1"[..], false), ("i.png", &b"\x89PNG\0"[..], true)] {
            let path = base.join(name);
            std::fs::write(&path, body).unwrap();
            assert_eq!(read_outside(&path).is_ok(), ok, "{name}");
        }
        assert!(read_outside(&base).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
