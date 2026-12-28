use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use walkdir::WalkDir;

const MAX_READ_BYTES: usize = 32 * 1024 * 1024;
const MAX_OUTPUT_CHARS: usize = 5_000;
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".work"];

static CACHE: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("assistant-folders.json"))
}

fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    #[cfg(windows)]
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        if let Some(unc) = stripped.strip_prefix("UNC\\") {
            return format!(r"\\{unc}");
        }
        return stripped.to_string();
    }
    s.into_owned()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let a = display_path(a);
    let b = display_path(b);
    if cfg!(windows) { a.eq_ignore_ascii_case(&b) } else { a == b }
}

fn load_roots(app: &AppHandle) -> Vec<PathBuf> {
    let mut guard = CACHE.lock().unwrap();
    if let Some(list) = guard.as_ref() {
        return list.clone();
    }
    let loaded: Vec<PathBuf> = config_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    *guard = Some(loaded.clone());
    loaded
}

fn save_roots(app: &AppHandle, roots: &[PathBuf]) -> Result<(), String> {
    let path = config_path(app).ok_or("no config dir")?;
    let list: Vec<String> = roots.iter().map(|p| display_path(p)).collect();
    let bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
    if !crate::art::write_atomic(&path, &bytes) {
        return Err("could not save allowed folders".into());
    }
    *CACHE.lock().unwrap() = Some(roots.to_vec());
    Ok(())
}

fn validate_folder(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("folder path is empty".into());
    }
    let path = PathBuf::from(trimmed);
    let canon = std::fs::canonicalize(&path).map_err(|e| format!("{trimmed}: {e}"))?;
    if !canon.is_dir() {
        return Err(format!("{trimmed} is not a folder"));
    }
    if canon.parent().is_none() {
        return Err("cannot allow an entire drive or filesystem root".into());
    }
    Ok(PathBuf::from(display_path(&canon)))
}

#[tauri::command]
pub(crate) fn assistant_folders_list(app: AppHandle) -> Vec<String> {
    load_roots(&app).iter().map(|p| display_path(p)).collect()
}

#[tauri::command]
pub(crate) fn assistant_folders_add(app: AppHandle, path: String) -> Result<Vec<String>, String> {
    let dir = validate_folder(&path)?;
    let mut roots = load_roots(&app);
    if !roots.iter().any(|r| same_path(r, &dir)) {
        roots.push(dir);
        save_roots(&app, &roots)?;
    }
    Ok(roots.iter().map(|p| display_path(p)).collect())
}

#[tauri::command]
pub(crate) fn assistant_folders_remove(app: AppHandle, path: String) -> Result<Vec<String>, String> {
    let target = PathBuf::from(path.trim());
    let mut roots = load_roots(&app);
    roots.retain(|r| !same_path(r, &target));
    save_roots(&app, &roots)?;
    Ok(roots.iter().map(|p| display_path(p)).collect())
}

pub(crate) fn is_secret_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || matches!(name.as_str(), "id_rsa" | "id_ed25519" | "id_ecdsa" | "credentials.json" | ".npmrc" | ".netrc")
        || matches!(ext.as_str(), "pem" | "key" | "p12" | "pfx" | "dpapi")
}

fn resolve_in_roots(roots: &[PathBuf], raw: &str) -> Result<PathBuf, String> {
    if roots.is_empty() {
        return Err("No local folders are allowed yet. Add a folder in Settings > Assistant > Allowed folders.".into());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("path is empty".into());
    }
    let req = PathBuf::from(trimmed);
    if req.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("path cannot contain ..".into());
    }
    let canon_roots: Vec<PathBuf> = roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).collect();
    if canon_roots.is_empty() {
        return Err("None of the allowed folders exist on disk.".into());
    }
    let candidate = if req.is_absolute() {
        std::fs::canonicalize(&req).map_err(|e| format!("{trimmed}: {e}"))?
    } else if canon_roots.len() == 1 {
        std::fs::canonicalize(canon_roots[0].join(&req)).map_err(|e| format!("{trimmed}: {e}"))?
    } else {
        let mut hits: Vec<PathBuf> = canon_roots
            .iter()
            .filter_map(|r| std::fs::canonicalize(r.join(&req)).ok())
            .collect();
        if hits.is_empty() {
            if let Some(first) = req.components().next().and_then(|c| c.as_os_str().to_str()) {
                let rest: PathBuf = req.components().skip(1).collect();
                for r in &canon_roots {
                    if r.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(first)) {
                        if let Ok(c) = std::fs::canonicalize(r.join(&rest)) {
                            hits.push(c);
                        }
                    }
                }
            }
        }
        match hits.len() {
            0 => return Err(format!("{trimmed}: not found in any allowed folder")),
            1 => hits.remove(0),
            _ => return Err(format!("{trimmed}: matches multiple allowed folders; pass the full path")),
        }
    };
    if !canon_roots.iter().any(|r| candidate.starts_with(r)) {
        return Err("path is outside the allowed folders (configure in Settings > Assistant > Allowed folders)".into());
    }
    Ok(candidate)
}

pub(crate) fn is_allowed_build_file(app: &AppHandle, path: &Path) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !ext.eq_ignore_ascii_case("xml") && !ext.eq_ignore_ascii_case("build") {
        return Err("only .xml and .build files can be opened".into());
    }
    if crate::threads::is_attached(app, path) {
        return Ok(());
    }
    let roots = load_roots(app);
    let canon = resolve_in_roots(&roots, &path.to_string_lossy())?;
    if !canon.is_file() {
        return Err("not a file".into());
    }
    Ok(())
}

pub(crate) fn list_files(app: &AppHandle, path: Option<&str>, query: Option<&str>, limit: usize) -> Result<Value, String> {
    let roots = load_roots(app);
    list_files_in(&roots, path, query, limit)
}

fn list_files_in(roots: &[PathBuf], path: Option<&str>, query: Option<&str>, limit: usize) -> Result<Value, String> {
    let limit = limit.clamp(1, 200);
    let path = path.map(str::trim).filter(|s| !s.is_empty());
    let query = query.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase());

    if path.is_none() && query.is_none() {
        let folders: Vec<Value> = roots
            .iter()
            .map(|r| json!({ "path": display_path(r), "exists": r.is_dir() }))
            .collect();
        return Ok(json!({
            "folders": folders,
            "note": if folders.is_empty() {
                "No local folders are allowed yet. The user can add folders in Settings > Assistant > Allowed folders."
            } else {
                "Pass any folder path to list its files, or pass `query` to search filenames inside allowed folders."
            }
        }));
    }

    let targets: Vec<PathBuf> = match path {
        Some(p) => {
            let dir = resolve_in_roots(roots, p)?;
            if !dir.is_dir() {
                return Err(format!("{p} is a file; use read_local_file to read it"));
            }
            vec![dir]
        }
        None => {
            if roots.is_empty() {
                return Err("No local folders are allowed yet. Add a folder in Settings > Assistant > Allowed folders.".into());
            }
            roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).filter(|r| r.is_dir()).collect()
        }
    };

    let mut entries: Vec<Value> = Vec::new();
    let mut truncated = false;

    if let Some(q) = query {
        'outer: for root in &targets {
            let walker = WalkDir::new(root).max_depth(5).follow_links(false).into_iter().filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                !(e.file_type().is_dir() && SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s)))
            });
            for entry in walker.flatten() {
                if entry.depth() == 0 {
                    continue;
                }
                let p = entry.path();
                if entry.file_type().is_file() && is_secret_file(p) {
                    continue;
                }
                let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
                if !rel.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                if entries.len() >= limit {
                    truncated = true;
                    break 'outer;
                }
                let md = entry.metadata().ok();
                entries.push(json!({
                    "name": rel,
                    "path": display_path(p),
                    "kind": if entry.file_type().is_dir() { "dir" } else { "file" },
                    "size": md.filter(|m| m.is_file()).map(|m| m.len()),
                }));
            }
        }
    } else {
        let dir = &targets[0];
        let mut raw: Vec<(bool, String, PathBuf, Option<u64>)> = Vec::new();
        for item in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            let p = item.path();
            let name = item.file_name().to_string_lossy().into_owned();
            let ft = match item.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            let is_dir = ft.is_dir();
            if is_dir && SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s)) {
                continue;
            }
            if !is_dir && is_secret_file(&p) {
                continue;
            }
            let size = if is_dir { None } else { item.metadata().ok().map(|m| m.len()) };
            raw.push((is_dir, name, p, size));
        }
        raw.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase())));
        if raw.len() > limit {
            truncated = true;
            raw.truncate(limit);
        }
        for (is_dir, name, p, size) in raw {
            entries.push(json!({
                "name": name,
                "path": display_path(&p),
                "kind": if is_dir { "dir" } else { "file" },
                "size": size,
            }));
        }
    }

    Ok(json!({
        "path": path.map(|_| display_path(&targets[0])),
        "entries": entries,
        "truncated": truncated,
    }))
}

pub(crate) fn read_file(app: &AppHandle, path: &str, offset: usize, limit: usize, find: Option<&str>) -> Result<Value, String> {
    let mut roots = load_roots(app);
    if crate::threads::is_attached(app, Path::new(path)) {
        roots.extend(Path::new(path).parent().map(Path::to_path_buf));
    }
    read_file_in(&roots, path, offset, limit, find)
}

fn read_file_in(roots: &[PathBuf], path: &str, offset: usize, limit: usize, find: Option<&str>) -> Result<Value, String> {
    let canon = resolve_in_roots(roots, path)?;
    if !canon.is_file() {
        return Err(format!("{path} is a directory; use list_local_files"));
    }
    if is_secret_file(&canon) {
        return Err("reading credential or key files is blocked".into());
    }
    let meta = std::fs::metadata(&canon).map_err(|e| e.to_string())?;
    let total_bytes = meta.len();
    if total_bytes as usize > MAX_READ_BYTES {
        return Err(format!("file is {} MB; files over 32 MB cannot be read directly", total_bytes / (1024 * 1024)));
    }

    let mut probe = File::open(&canon).map_err(|e| e.to_string())?;
    let mut head = [0u8; 4096];
    let n = probe.read(&mut head).map_err(|e| e.to_string())?;
    if head[..n].contains(&0) {
        return Err("binary files cannot be read as text".into());
    }
    drop(probe);

    let file = File::open(&canon).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);
    let find = find.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase());
    let start_line = offset.max(1);
    let max_lines = limit.clamp(1, 200);

    let mut out = String::new();
    let mut shown = 0usize;
    let mut truncated = false;
    let mut last_line = 0usize;
    let mut total_lines = 0usize;

    for (idx, line) in reader.lines().enumerate() {
        let line_no = idx + 1;
        total_lines = line_no;
        let text = match line {
            Ok(t) => t,
            Err(_) => continue,
        };
        if line_no < start_line {
            continue;
        }
        if let Some(ref needle) = find {
            if !text.to_ascii_lowercase().contains(needle) {
                continue;
            }
        }
        if shown >= max_lines {
            truncated = true;
            break;
        }
        let clipped: String = if text.len() > 400 {
            format!("{}…", text.chars().take(400).collect::<String>())
        } else {
            text
        };
        let formatted = format!("{line_no}: {clipped}\n");
        if out.len() + formatted.len() > MAX_OUTPUT_CHARS && shown > 0 {
            truncated = true;
            break;
        }
        out.push_str(&formatted);
        shown += 1;
        last_line = line_no;
    }

    Ok(json!({
        "path": display_path(&canon),
        "bytes": total_bytes,
        "offset": start_line,
        "linesShown": shown,
        "lastLine": last_line,
        "totalLinesScanned": total_lines,
        "truncated": truncated,
        "content": out,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pob-redux-local-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn containment_blocks_escape_and_secret_files() {
        let base = scratch("contain");
        let allowed = base.join("corpus");
        let outside = base.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(allowed.join("notes.md"), "line one\nline two\nspark build\n").unwrap();
        std::fs::write(allowed.join(".env"), "SECRET=1").unwrap();
        std::fs::write(outside.join("secret.txt"), "nope").unwrap();

        let roots = vec![allowed.clone()];
        assert!(read_file_in(&roots, &outside.join("secret.txt").to_string_lossy(), 1, 50, None).is_err());
        assert!(read_file_in(&roots, "../outside/secret.txt", 1, 50, None).is_err());
        assert!(read_file_in(&roots, &allowed.join(".env").to_string_lossy(), 1, 50, None).is_err());

        let ok = read_file_in(&roots, "notes.md", 1, 50, None).unwrap();
        assert_eq!(ok["linesShown"], 3);
        assert!(ok["content"].as_str().unwrap().contains("spark build"));

        let found = read_file_in(&roots, "notes.md", 1, 50, Some("SPARK")).unwrap();
        assert_eq!(found["linesShown"], 1);
        assert!(found["content"].as_str().unwrap().contains("3: spark build"));

        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn list_and_search_respect_roots_and_skip_secrets() {
        let base = scratch("list");
        let sub = base.join("poe2");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("analysis.md"), "# Analysis\n").unwrap();
        std::fs::write(sub.join("key.pem"), "private").unwrap();
        std::fs::write(sub.join("bin.dat"), b"\0\x01\x02").unwrap();

        let roots = vec![base.clone()];
        let overview = list_files_in(&roots, None, None, 50).unwrap();
        assert_eq!(overview["folders"].as_array().unwrap().len(), 1);

        let search = list_files_in(&roots, None, Some("analysis"), 50).unwrap();
        let entries = search["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["name"], "poe2/analysis.md");

        let secret = list_files_in(&roots, Some(&sub.to_string_lossy()), None, 50).unwrap();
        let names: Vec<&str> = secret["entries"].as_array().unwrap().iter().filter_map(|e| e["name"].as_str()).collect();
        assert!(!names.contains(&"key.pem"));

        assert!(read_file_in(&roots, "poe2/bin.dat", 1, 50, None).is_err());

        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn validates_against_filesystem_roots() {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        assert!(validate_folder(root).is_err());
        assert!(validate_folder("").is_err());
    }
}
