use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use pobredux_plugin_api::{Dir, Game, Host, Plugin, ToolError, ToolOutput, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub struct Stash;

pub static PLUGIN: Stash = Stash;
static STASH_LOCK: Mutex<()> = Mutex::new(());

const DEFAULT_PROFILE: &str = "Default";
const POE2_ONLY: &[Game] = &[Game::Poe2];

const GUIDE: &str = "### Currency tracker (plugin)

Turn it on in Settings > Plugins to add a Currency view modeled after Path of Exile 2's currency and league affinity tabs (Currency, Essences, Socketables, Breach, Delirium, Ritual, and Abyss). It needs no build.

- Left-click a slot to add 1 (Shift +10), right-click to remove 1 (Shift -10), scroll wheel for +/-1, or click the number badge (or middle-click) to type an exact count.
- Create separate profiles per league (for example Standard, SSF, or HC). Stashes save automatically to PoB Redux's plugin data folder.";

const INSTRUCTIONS: &str =
    "When the Stash plugin is enabled in PoE2, call `get_stash` to inspect the user's owned crafting currencies, essences, omens, and socketables before suggesting crafting steps.";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct StashProfile {
    updated_epoch: u64,
    items: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct StashInventory {
    updated_epoch: u64,
    active_profile: String,
    profiles: BTreeMap<String, StashProfile>,
    items: BTreeMap<String, u32>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl StashInventory {
    fn normalize(&mut self) {
        if self.active_profile.trim().is_empty() {
            self.active_profile = DEFAULT_PROFILE.to_string();
        }
        if self.profiles.is_empty() {
            let mut clean = std::mem::take(&mut self.items);
            clean.retain(|k, v| !k.trim().is_empty() && *v > 0);
            self.profiles.insert(
                self.active_profile.clone(),
                StashProfile {
                    updated_epoch: self.updated_epoch,
                    items: clean,
                },
            );
        } else if !self.profiles.contains_key(&self.active_profile) {
            if let Some(first) = self.profiles.keys().next().cloned() {
                self.active_profile = first;
            }
        }
        for p in self.profiles.values_mut() {
            p.items.retain(|k, v| !k.trim().is_empty() && *v > 0);
        }
        self.sync_items();
    }

    fn sync_items(&mut self) {
        self.items = self
            .profiles
            .get(&self.active_profile)
            .map(|p| p.items.clone())
            .unwrap_or_default();
    }

    fn adjust_item(&mut self, name: &str, delta: i32, epoch: u64) {
        self.normalize();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let p = self
            .profiles
            .entry(self.active_profile.clone())
            .or_default();
        let cur = i64::from(p.items.get(trimmed).copied().unwrap_or(0));
        let next = (cur + i64::from(delta)).clamp(0, 999_999) as u32;
        if next == 0 {
            p.items.remove(trimmed);
        } else {
            p.items.insert(trimmed.to_string(), next);
        }
        p.updated_epoch = epoch;
        self.updated_epoch = epoch;
        self.sync_items();
    }

    fn set_item(&mut self, name: &str, qty: u32, epoch: u64) {
        self.normalize();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let p = self
            .profiles
            .entry(self.active_profile.clone())
            .or_default();
        let clamped = qty.min(999_999);
        if clamped == 0 {
            p.items.remove(trimmed);
        } else {
            p.items.insert(trimmed.to_string(), clamped);
        }
        p.updated_epoch = epoch;
        self.updated_epoch = epoch;
        self.sync_items();
    }

    fn select_profile(&mut self, name: &str) -> Result<(), String> {
        self.normalize();
        let trimmed = name.trim();
        if !self.profiles.contains_key(trimmed) {
            return Err(format!("stash profile '{trimmed}' does not exist"));
        }
        self.active_profile = trimmed.to_string();
        self.sync_items();
        Ok(())
    }

    fn create_profile(&mut self, name: &str, epoch: u64) -> Result<(), String> {
        self.normalize();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("profile name cannot be empty".to_string());
        }
        if self.profiles.contains_key(trimmed) {
            return Err(format!("stash profile '{trimmed}' already exists"));
        }
        self.profiles.insert(
            trimmed.to_string(),
            StashProfile {
                updated_epoch: epoch,
                items: BTreeMap::new(),
            },
        );
        self.active_profile = trimmed.to_string();
        self.updated_epoch = epoch;
        self.sync_items();
        Ok(())
    }

    fn rename_profile(&mut self, old_name: &str, new_name: &str, epoch: u64) -> Result<(), String> {
        self.normalize();
        let old_t = old_name.trim();
        let new_t = new_name.trim();
        if new_t.is_empty() {
            return Err("new profile name cannot be empty".to_string());
        }
        if old_t == new_t {
            return Ok(());
        }
        if self.profiles.contains_key(new_t) {
            return Err(format!("stash profile '{new_t}' already exists"));
        }
        let Some(profile) = self.profiles.remove(old_t) else {
            return Err(format!("stash profile '{old_t}' does not exist"));
        };
        self.profiles.insert(new_t.to_string(), profile);
        if self.active_profile == old_t {
            self.active_profile = new_t.to_string();
        }
        self.updated_epoch = epoch;
        self.sync_items();
        Ok(())
    }

    fn delete_profile(&mut self, name: &str, epoch: u64) -> Result<(), String> {
        self.normalize();
        let trimmed = name.trim();
        if self.profiles.len() <= 1 {
            return Err("cannot delete the last stash profile".to_string());
        }
        if self.profiles.remove(trimmed).is_none() {
            return Err(format!("stash profile '{trimmed}' does not exist"));
        }
        if self.active_profile == trimmed {
            if let Some(first) = self.profiles.keys().next().cloned() {
                self.active_profile = first;
            }
        }
        self.updated_epoch = epoch;
        self.sync_items();
        Ok(())
    }

    fn reset_active_profile(&mut self, epoch: u64) {
        self.normalize();
        let p = self
            .profiles
            .entry(self.active_profile.clone())
            .or_default();
        p.items.clear();
        p.updated_epoch = epoch;
        self.updated_epoch = epoch;
        self.sync_items();
    }
}

fn stash_file(host: &dyn Host) -> Result<PathBuf, String> {
    let dir = host.dir(Dir::Data)?.join("poe2");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("stash.json"))
}

fn load_inv(host: &dyn Host) -> Result<StashInventory, String> {
    let path = stash_file(host)?;
    let mut inv = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<StashInventory>(&bytes)
            .map_err(|e| format!("failed to parse {}: {e}", path.display()))?,
        Err(e) if e.kind() == ErrorKind::NotFound => StashInventory::default(),
        Err(e) => return Err(format!("failed to read {}: {e}", path.display())),
    };
    inv.normalize();
    Ok(inv)
}

fn save_inv(host: &dyn Host, inv: &StashInventory) -> Result<Value, String> {
    let path = stash_file(host)?;
    let bytes = serde_json::to_vec_pretty(inv).map_err(|e| e.to_string())?;
    host.write_atomic(&path, &bytes)?;
    let val = serde_json::to_value(inv).map_err(|e| e.to_string())?;
    host.emit("updated", val.clone());
    Ok(val)
}

impl Plugin for Stash {
    fn id(&self) -> &'static str {
        "stash"
    }

    fn games(&self) -> &'static [Game] {
        POE2_ONLY
    }

    fn command(&self, host: &dyn Host, name: &str, args: Value) -> Result<Value, String> {
        match name {
            "load" => {
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let inv = load_inv(host)?;
                serde_json::to_value(inv).map_err(|e| e.to_string())
            }
            "adjust" => {
                let item = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("missing item name")?;
                let delta = args
                    .get("delta")
                    .and_then(Value::as_i64)
                    .ok_or("missing delta")?
                    .clamp(-999_999, 999_999) as i32;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.adjust_item(item, delta, now_epoch());
                save_inv(host, &inv)
            }
            "set" => {
                let item = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("missing item name")?;
                let qty = args
                    .get("qty")
                    .and_then(Value::as_u64)
                    .ok_or("missing qty")?
                    .min(999_999) as u32;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.set_item(item, qty, now_epoch());
                save_inv(host, &inv)
            }
            "select_profile" => {
                let profile = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("missing profile name")?;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.select_profile(profile)?;
                save_inv(host, &inv)
            }
            "create_profile" => {
                let profile = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("missing profile name")?;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.create_profile(profile, now_epoch())?;
                save_inv(host, &inv)
            }
            "rename_profile" => {
                let old_name = args
                    .get("oldName")
                    .and_then(Value::as_str)
                    .ok_or("missing oldName")?;
                let new_name = args
                    .get("newName")
                    .and_then(Value::as_str)
                    .ok_or("missing newName")?;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.rename_profile(old_name, new_name, now_epoch())?;
                save_inv(host, &inv)
            }
            "delete_profile" => {
                let profile = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("missing profile name")?;
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.delete_profile(profile, now_epoch())?;
                save_inv(host, &inv)
            }
            "reset_profile" => {
                let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut inv = load_inv(host)?;
                inv.reset_active_profile(now_epoch());
                save_inv(host, &inv)
            }
            _ => Err(format!("stash has no command {name}")),
        }
    }

    fn tools(&self, game: Game) -> Vec<ToolSpec> {
        if game != Game::Poe2 {
            return Vec::new();
        }
        vec![ToolSpec {
            name: "get_stash",
            description: "Return the user's tracked PoE 2 crafting stash profile and owned item counts."
                .into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "profile": {
                        "type": "string",
                        "description": "Optional profile name; defaults to the active stash profile."
                    }
                }
            }),
            read_only: true,
            idempotent: true,
            open_world: false,
            assistant: true,
        }]
    }

    fn call_tool(
        &self,
        host: &dyn Host,
        name: &str,
        args: Map<String, Value>,
    ) -> Result<ToolOutput, ToolError> {
        if name != "get_stash" {
            return Err(ToolError::Invalid(format!("unknown tool {name}")));
        }
        let inv = {
            let _guard = STASH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            load_inv(host).map_err(ToolError::Failed)?
        };
        let requested = args.get("profile").and_then(Value::as_str);
        let (profile_name, items) = match requested {
            Some(p) => match inv.profiles.get(p) {
                Some(prof) => (p.to_string(), prof.items.clone()),
                None => {
                    return Err(ToolError::Invalid(format!(
                        "stash profile '{p}' does not exist"
                    )));
                }
            },
            None => (inv.active_profile.clone(), inv.items.clone()),
        };
        Ok(ToolOutput {
            value: json!({
                "active_profile": inv.active_profile,
                "profile": profile_name,
                "profiles": inv.profiles.keys().collect::<Vec<_>>(),
                "owned_count": items.len(),
                "items": items,
            }),
            changed: false,
        })
    }

    fn instructions(&self, game: Game) -> Option<&'static str> {
        (game == Game::Poe2).then_some(INSTRUCTIONS)
    }

    fn guide(&self, game: Game) -> Option<&'static str> {
        (game == Game::Poe2).then_some(GUIDE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stash_inventory_profiles_and_adjustments() {
        let mut inv = StashInventory::default();
        inv.normalize();
        assert_eq!(inv.active_profile, DEFAULT_PROFILE);

        inv.adjust_item("Exalted Orb", 10, 100);
        assert_eq!(inv.items.get("Exalted Orb"), Some(&10));
        inv.adjust_item("Exalted Orb", -20, 101);
        assert!(!inv.items.contains_key("Exalted Orb"));

        inv.create_profile("SSF", 102).unwrap();
        inv.set_item("Divine Orb", 4, 103);
        assert_eq!(inv.items.get("Divine Orb"), Some(&4));

        inv.rename_profile("SSF", "HC SSF", 104).unwrap();
        assert_eq!(inv.active_profile, "HC SSF");

        inv.reset_active_profile(105);
        assert!(inv.items.is_empty());

        inv.select_profile(DEFAULT_PROFILE).unwrap();
        inv.delete_profile("HC SSF", 106).unwrap();
        assert!(inv.delete_profile(DEFAULT_PROFILE, 107).is_err());
    }
}
