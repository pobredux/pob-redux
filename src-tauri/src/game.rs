//! The game a session works on. Each game has its own vendored Path of
//! Building (`pob` for PoE2, `pob1` for PoE1 under the app's resources), its
//! own builds folder (under Documents unless the user picks another), and its
//! own engine; switching reboots the engine. The choices persist in the app's
//! config directory.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::Manager;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Game {
    Poe1,
    Poe2,
}

impl Game {
    pub fn id(self) -> &'static str {
        match self {
            Game::Poe1 => "poe1",
            Game::Poe2 => "poe2",
        }
    }

    pub fn from_id(s: &str) -> Option<Game> {
        match s.trim().to_ascii_lowercase().as_str() {
            "poe1" | "1" => Some(Game::Poe1),
            "poe2" | "2" => Some(Game::Poe2),
            _ => None,
        }
    }

    /// Directory name under the app's resources (what pob-sync writes).
    pub fn resource_dir(self) -> &'static str {
        match self {
            Game::Poe1 => "pob1",
            Game::Poe2 => "pob",
        }
    }

    /// The folder PoB itself appends to the user directory (Launch.lua's APP_NAME).
    pub fn user_subdir(self) -> &'static str {
        match self {
            Game::Poe1 => "Path of Building",
            Game::Poe2 => "Path of Building (PoE2)",
        }
    }

    pub fn env_root(self) -> &'static str {
        match self {
            Game::Poe1 => "POB_REDUX_POB1_ROOT",
            Game::Poe2 => "POB_REDUX_POB_ROOT",
        }
    }

    /// Which game a build XML belongs to, by its root element.
    pub fn of_build_xml(head: &str) -> Option<Game> {
        let mut rest = head;
        loop {
            let i = rest.find('<')?;
            rest = &rest[i..];
            if rest.starts_with("<!--") {
                rest = &rest[rest.find("-->")? + 3..];
                continue;
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                rest = &rest[rest.find('>')? + 1..];
                continue;
            }
            let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            return match name.as_str() {
                "PathOfBuilding2" => Some(Game::Poe2),
                "PathOfBuilding" => Some(Game::Poe1),
                _ => None,
            };
        }
    }
}

/// Builds folders the user chose in place of the default under Documents.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct BuildsDirs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poe1: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poe2: Option<PathBuf>,
}

impl BuildsDirs {
    pub fn get(&self, game: Game) -> Option<&PathBuf> {
        match game {
            Game::Poe1 => self.poe1.as_ref(),
            Game::Poe2 => self.poe2.as_ref(),
        }
    }

    pub fn set(&mut self, game: Game, dir: Option<PathBuf>) {
        match game {
            Game::Poe1 => self.poe1 = dir,
            Game::Poe2 => self.poe2 = dir,
        }
    }
}

/// Last window position, size and maximised state, restored on startup.
#[derive(Serialize, Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub maximized: Option<bool>,
}

impl WindowState {
    pub fn apply_to_window(&self, window: &tauri::WebviewWindow) {
        if let Some(size) = self
            .width
            .zip(self.height)
            .map(|(w, h)| tauri::Size::Physical(tauri::PhysicalSize { width: w as u32, height: h as u32 }))
        {
            let _ = window.set_size(size);
        }
        if let Some(pos) = self.x.zip(self.y).map(|(x, y)| {
            tauri::Position::Physical(tauri::PhysicalPosition { x: x as i32, y: y as i32 })
        }) {
            let _ = window.set_position(pos);
        }
        if self.maximized == Some(true) {
            let _ = window.maximize();
        } else if self.maximized == Some(false) {
            let _ = window.unmaximize();
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Settings {
    pub game: Option<Game>,
    #[serde(default)]
    pub builds_dirs: BuildsDirs,
    #[serde(default)]
    pub window_state: WindowState,
}

fn settings_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load_settings(app: &tauri::AppHandle) -> Settings {
    settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(app: &tauri::AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app).ok_or("no config directory")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_root_element() {
        assert_eq!(Game::of_build_xml("<?xml version=\"1.0\"?>\n<PathOfBuilding2>"), Some(Game::Poe2));
        assert_eq!(Game::of_build_xml("<!-- x -->\n<PathOfBuilding>"), Some(Game::Poe1));
        assert_eq!(Game::of_build_xml("<Build>"), None);
        assert_eq!(Game::of_build_xml("no xml"), None);
    }

    #[test]
    fn settings_keep_each_games_builds_folder() {
        let old: Settings = serde_json::from_str(r#"{"game":"poe2"}"#).unwrap();
        assert!(old.builds_dirs.get(Game::Poe2).is_none());
        let mut s = old;
        s.builds_dirs.set(Game::Poe1, Some(PathBuf::from("D:/PoB1")));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.builds_dirs.get(Game::Poe1), Some(&PathBuf::from("D:/PoB1")));
        assert!(back.builds_dirs.get(Game::Poe2).is_none());
        assert_eq!(back.game, Some(Game::Poe2));
    }
}
