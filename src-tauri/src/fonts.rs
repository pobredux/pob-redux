use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{ipc::Response, AppHandle, Manager};

const EXTENSIONS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

fn font_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("fonts")).map_err(|e| e.to_string())
}

fn plain_name(file: &str) -> Result<&Path, String> {
    let p = Path::new(file);
    if file.is_empty() || p.file_name() != Some(p.as_os_str()) {
        return Err(format!("not a font file name: {file}"));
    }
    Ok(p)
}

fn font_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

#[tauri::command]
pub async fn font_import(app: AppHandle, path: String) -> Result<String, String> {
    let src = Path::new(&path);
    let ext = font_extension(src).ok_or_else(|| format!("not a font file: {path}"))?;
    let dir = font_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let file = format!("font-{millis}.{ext}");
    std::fs::copy(src, dir.join(&file)).map_err(|e| format!("{path}: {e}"))?;
    Ok(file)
}

#[tauri::command]
pub async fn font_read(app: AppHandle, file: String) -> Result<Response, String> {
    let p = font_dir(&app)?.join(plain_name(&file)?);
    std::fs::read(&p).map(Response::new).map_err(|e| format!("{}: {e}", p.display()))
}

#[tauri::command]
pub async fn font_delete(app: AppHandle, file: String) -> Result<(), String> {
    let p = font_dir(&app)?.join(plain_name(&file)?);
    match std::fs::remove_file(&p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", p.display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_reach_the_font_folder() {
        assert!(plain_name("font-1.ttf").is_ok());
        for bad in ["", "..", "../x.ttf", "a/b.ttf", "/etc/x.ttf"] {
            assert!(plain_name(bad).is_err(), "{bad}");
        }
        #[cfg(windows)]
        for bad in ["..\\x.ttf", "C:\\x.ttf"] {
            assert!(plain_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_font_extensions_import() {
        assert_eq!(font_extension(Path::new("C:/Fonts/Inter.TTF")).as_deref(), Some("ttf"));
        assert_eq!(font_extension(Path::new("a.woff2")).as_deref(), Some("woff2"));
        assert_eq!(font_extension(Path::new("a.exe")), None);
        assert_eq!(font_extension(Path::new("noext")), None);
    }
}
