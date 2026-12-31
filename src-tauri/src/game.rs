//! The game a session works on. Each game has its own vendored Path of
//! Building (`pob` for PoE2, `pob1` for PoE1 under the app's resources), its
//! own builds folder (under Documents unless the user picks another), and its
//! own engine; switching reboots the engine. The choices persist in the app's
//! config directory.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::gpu::{GpuMode, GpuTrial, GraphicsOptions};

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

    pub fn label(self) -> &'static str {
        match self {
            Game::Poe1 => "Path of Exile 1",
            Game::Poe2 => "Path of Exile 2",
        }
    }

    pub fn other(self) -> Game {
        match self {
            Game::Poe1 => Game::Poe2,
            Game::Poe2 => Game::Poe1,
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

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Settings {
    pub game: Option<Game>,
    #[serde(default)]
    pub builds_dirs: BuildsDirs,
    #[serde(default, skip_serializing_if = "GpuMode::is_auto")]
    pub gpu: GpuMode,
    #[serde(default, skip_serializing_if = "GraphicsOptions::is_default")]
    pub graphics: GraphicsOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_trial: Option<GpuTrial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_rule: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tray: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_engine_off: bool,
}

fn settings_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn read_settings(path: &Path) -> Settings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn write_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    if !crate::art::write_atomic(path, text.as_bytes()) {
        return Err(format!("{}: could not write settings", path.display()));
    }
    Ok(())
}

pub fn load_settings(app: &tauri::AppHandle) -> Settings {
    settings_path(app).map(|p| read_settings(&p)).unwrap_or_default()
}

pub fn save_settings(app: &tauri::AppHandle, settings: &Settings) -> Result<(), String> {
    write_settings(&settings_path(app).ok_or("no config directory")?, settings)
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
    fn the_native_engine_is_on_until_it_is_turned_off() {
        let mut settings: Settings = serde_json::from_str(r#"{"game":"poe1","tray":true}"#).unwrap();
        assert!(!settings.native_engine_off);
        assert!(!serde_json::to_string(&settings).unwrap().contains("native_engine_off"));
        settings.native_engine_off = true;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(back.native_engine_off && back.tray);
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
